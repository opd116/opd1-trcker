//! Replays real Riot client answers through the whole tracker (R215).
//!
//! `testdata/captures/2026-12-03/` holds four stages the user captured on their
//! own PC with the OPD1 Capture tool, in the order they happened: the menus, a
//! Deathmatch, a Competitive match in progress and a later Agent Select. Each
//! `.json.gz` bundle is `{"meta": …, "files": {"<name>.json": <Riot's answer>}}`.
//! Before they were committed, every player's puuid and every match / party id
//! was replaced with a stand-in (the user's own puuid is the harness's `ME`) and
//! two letters were added to every Riot name; ranks, levels, stats, agents and
//! every other field are exactly as Riot sent them.
//!
//! The test serves those answers from the mock Riot client and drives the real
//! poller through the four stages. It checks what must hold for any real data
//! (stage, roster size, the hidden-name rules, nothing left loading, R150) and
//! prints each stage's cards. With `OPD1_REPLAY_OUT=<dir>` it also writes each
//! stage's live state as `<stage>.live.json` (the UI's wire format), so the
//! cards can be rendered by the UI.
//!
//! Run it with:
//!
//! ```text
//! cargo test -p opd1-trcker replay -- --nocapture
//! ```

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use serde_json::{json, Value};
use wiremock::matchers::path_regex;
use wiremock::{Mock, Request, ResponseTemplate};

use opd1_core::model::{DisplayName, Field, LiveState, PlayerCard, Team};
use opd1_core::presence::Stage;

use super::*;
use crate::poll::Poller;

const CAPTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/captures/2026-12-03");

/// One captured stage.
pub(super) struct Bundle {
    pub(super) label: String,
    pub(super) files: HashMap<String, Value>,
    /// When the capture tool saved this stage (`meta.capturedAtUtc`).
    pub(super) captured_at: String,
}

impl Bundle {
    pub(super) fn load(stem: &str) -> Bundle {
        let raw = std::fs::read(format!("{CAPTURES}/{stem}.json.gz")).expect("capture bundle");
        let mut text = String::new();
        flate2::read::GzDecoder::new(raw.as_slice())
            .read_to_string(&mut text)
            .expect("gzip bundle");
        let mut v: Value = serde_json::from_str(&text).expect("bundle JSON");
        let files = serde_json::from_value(v["files"].take()).expect("bundle files");
        Bundle {
            label: stem.to_string(),
            files,
            captured_at: v["meta"]["capturedAtUtc"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        }
    }

    /// The own presence's private blob (`sessionLoopState`, `queueId`, …).
    pub(super) fn blob(&self) -> Value {
        let own = self.files["presences.json"]["presences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["product"] == "valorant")
            .expect("own VALORANT presence");
        serde_json::from_slice(&BASE64.decode(own["private"].as_str().unwrap()).unwrap()).unwrap()
    }
}

/// What the mock client serves: the current stage's answers first, then (for
/// answers that don't depend on the stage) the other stages' answers.
pub(super) struct Replay {
    pub(super) stages: Vec<Bundle>,
    pub(super) current: usize,
    /// Every name-service ask: (stage label, puuids asked).
    pub(super) asks: Vec<(String, Vec<String>)>,
    /// Riot IDs Riot gave out anywhere in the captures, by puuid.
    pub(super) names: HashMap<String, (String, String)>,
}

/// Answers whose content follows the live stage: only the current stage's
/// capture may answer them (a Lobby must not find a running match).
fn stage_bound(file: &str) -> bool {
    ["presences", "pregame_", "coregame_", "party_of", "party."]
        .iter()
        .any(|p| file.starts_with(p))
}

impl Replay {
    /// The answer nearest in time: the current stage's, else the latest
    /// earlier stage's (what Riot said last), else the earliest later one's.
    fn find(&self, file: &str) -> Option<Value> {
        let cur = &self.stages[self.current];
        if let Some(v) = cur.files.get(file) {
            return Some(v.clone());
        }
        if stage_bound(file) {
            return None;
        }
        let earlier = self.stages[..self.current].iter().rev();
        let later = self.stages[self.current + 1..].iter();
        earlier
            .chain(later)
            .find_map(|b| b.files.get(file).cloned())
    }

    pub(super) fn answer(&mut self, req: &Request) -> ResponseTemplate {
        let p = req.url.path().to_string();
        let q: HashMap<String, String> = req.url.query_pairs().into_owned().collect();
        let first_page = q.get("startIndex").is_none_or(|s| s == "0");
        let seg: Vec<&str> = p.trim_start_matches('/').split('/').collect();
        if req.method.as_str() == "PUT" && p == "/name-service/v2/players" {
            let asked: Vec<String> = serde_json::from_slice(&req.body).unwrap_or_default();
            let label = self.stages[self.current].label.clone();
            self.asks.push((label, asked.clone()));
            let answer: Vec<Value> = asked
                .iter()
                .map(|s| {
                    let (n, t) = self.names.get(s).cloned().unwrap_or_default();
                    json!({"DisplayName": "", "Subject": s, "GameName": n, "TagLine": t})
                })
                .collect();
            return ResponseTemplate::new(200).set_body_json(answer);
        }
        let file = match seg.as_slice() {
            ["chat", "v4", "presences"] => "presences.json".to_string(),
            ["chat", "v1", "session"] => "chat_session.json".to_string(),
            ["content-service", "v3", "content"] => "content.json".to_string(),
            ["personalization", "v3", "players", _, "playerloadout"] => {
                "player_loadout.json".to_string()
            }
            ["store", "v1", "entitlements", ..] => "owned_skins.json".to_string(),
            ["parties", "v1", "players", _] => "party_of.json".to_string(),
            ["parties", "v1", "parties", _] => "party.json".to_string(),
            ["pregame", "v1", "players", _] => "pregame_player.json".to_string(),
            ["pregame", "v1", "matches", _] => "pregame_match.json".to_string(),
            ["pregame", "v1", "matches", _, "loadouts"] => "pregame_loadouts.json".to_string(),
            ["core-game", "v1", "players", _] => "coregame_player.json".to_string(),
            ["core-game", "v1", "matches", _] => "coregame_match.json".to_string(),
            ["core-game", "v1", "matches", _, "loadouts"] => "coregame_loadouts.json".to_string(),
            ["mmr", "v1", "players", s] => format!("mmr.{s}.json"),
            ["mmr", "v1", "players", s, "competitiveupdates"] => {
                if !first_page {
                    return ok(json!({"Subject": s, "Matches": []}));
                }
                format!("comp_updates.{s}.json")
            }
            ["match-history", "v1", "history", s] => {
                if !first_page {
                    return ok(
                        json!({"Subject": s, "BeginIndex": 0, "EndIndex": 0, "Total": 0, "History": []}),
                    );
                }
                if q.get("queue").map(String::as_str) == Some("competitive") {
                    return match self.find(&format!("match_history_competitive.{s}.json")) {
                        Some(v) => ok(v),
                        // Only the general list was captured: its competitive rows.
                        None => match self.find(&format!("match_history.{s}.json")) {
                            Some(mut v) => {
                                if let Some(h) = v["History"].as_array_mut() {
                                    h.retain(|e| e["QueueID"] == "competitive");
                                }
                                ok(v)
                            }
                            None => not_found(),
                        },
                    };
                }
                format!("match_history.{s}.json")
            }
            ["match-details", "v1", "matches", id] => format!("match_details.{id}.json"),
            _ => return not_found(),
        };
        self.find(&file).map(ok).unwrap_or_else(not_found)
    }
}

fn ok(v: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(v)
}

fn not_found() -> ResponseTemplate {
    ResponseTemplate::new(404).set_body_json(json!({
        "httpStatus": 404, "errorCode": "RESOURCE_NOT_FOUND", "message": "not in the capture"
    }))
}

/// Every Riot ID the captures carry (names.json, the chat session, the
/// match-details rows Riot left filled in).
pub(super) fn known_names(stages: &[Bundle]) -> HashMap<String, (String, String)> {
    let mut out = HashMap::new();
    for b in stages {
        for (name, v) in &b.files {
            if name == "names.json" {
                for e in v.as_array().into_iter().flatten() {
                    let n = e["GameName"].as_str().unwrap_or_default();
                    if !n.is_empty() {
                        out.insert(
                            e["Subject"].as_str().unwrap().to_string(),
                            (
                                n.to_string(),
                                e["TagLine"].as_str().unwrap_or_default().to_string(),
                            ),
                        );
                    }
                }
            } else if name.starts_with("match_details.") {
                for p in v["players"].as_array().into_iter().flatten() {
                    let n = p["gameName"].as_str().unwrap_or_default();
                    if !n.is_empty() {
                        out.insert(
                            p["subject"].as_str().unwrap().to_string(),
                            (
                                n.to_string(),
                                p["tagLine"].as_str().unwrap_or_default().to_string(),
                            ),
                        );
                    }
                }
            }
        }
    }
    out
}

/// The roster's incognito players in a stage's match (pregame or core-game).
pub(super) fn incognito_in(b: &Bundle) -> HashSet<String> {
    let players = b
        .files
        .get("pregame_match.json")
        .map(|m| m["AllyTeam"]["Players"].clone())
        .or_else(|| {
            b.files
                .get("coregame_match.json")
                .map(|m| m["Players"].clone())
        })
        .unwrap_or(Value::Null);
    players
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["PlayerIdentity"]["Incognito"] == true)
        .map(|p| p["Subject"].as_str().unwrap().to_string())
        .collect()
}

/// The card fields that load after the roster (R34): absent keys while loading.
fn still_loading(c: &PlayerCard) -> Vec<&'static str> {
    let mut out = Vec::new();
    if c.name.is_loading() {
        out.push("name");
    }
    if c.level.is_loading() {
        out.push("level");
    }
    if c.rank.is_loading() {
        out.push("rank");
    }
    if c.prev_act_tier.is_loading() {
        out.push("prevAct");
    }
    if c.peak.is_loading() {
        out.push("peak");
    }
    if c.kd.is_loading() {
        out.push("kd");
    }
    if c.hs_pct.is_loading() {
        out.push("hs");
    }
    if c.act_winrate.is_loading() {
        out.push("winrate");
    }
    if c.last5.is_loading() {
        out.push("last5");
    }
    out
}

/// Waits until every card on screen has every field (or 30 s), then a little
/// longer for the party marks, which may follow the cards (CLAUDE.md).
async fn settle(h: &Harness, label: &str) -> LiveState {
    let start = Instant::now();
    loop {
        let live = h.st.live_state();
        let pending: Vec<String> = live
            .players
            .iter()
            .filter_map(|c| {
                let l = still_loading(c);
                (!l.is_empty()).then(|| format!("{} {:?}", &c.puuid[24..], l))
            })
            .collect();
        if pending.is_empty() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{label}: cards still loading after 30 s: {pending:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    h.st.live_state()
}

fn tier_name(t: u64) -> &'static str {
    const T: [&str; 28] = [
        "Unranked",
        "?",
        "?",
        "Iron 1",
        "Iron 2",
        "Iron 3",
        "Bronze 1",
        "Bronze 2",
        "Bronze 3",
        "Silver 1",
        "Silver 2",
        "Silver 3",
        "Gold 1",
        "Gold 2",
        "Gold 3",
        "Plat 1",
        "Plat 2",
        "Plat 3",
        "Diamond 1",
        "Diamond 2",
        "Diamond 3",
        "Ascendant 1",
        "Ascendant 2",
        "Ascendant 3",
        "Immortal 1",
        "Immortal 2",
        "Immortal 3",
        "Radiant",
    ];
    T.get(t as usize).copied().unwrap_or("?")
}

/// One readable line per card (the test's printed report).
fn report(label: &str, live: &LiveState) {
    println!(
        "\n=== {label}: stage {:?}, {} cards ===",
        live.stage,
        live.players.len()
    );
    for c in &live.players {
        let v = serde_json::to_value(c).unwrap();
        let name = match &c.name {
            Field::Value(DisplayName::Visible { name, tag }) => format!("{name}#{tag}"),
            Field::Value(DisplayName::Remembered { name, tag, .. }) => {
                format!("~{name}#{tag} (remembered)")
            }
            Field::Value(DisplayName::HiddenAgent { .. }) => "(hidden: agent name)".into(),
            Field::Value(DisplayName::HiddenPlayer) => "(Hidden Player)".into(),
            _ => "—".into(),
        };
        let rank = match v["rank"]["tier"].as_u64() {
            Some(t) => format!(
                "{} {}RR",
                tier_name(t),
                v["rank"]["rr"]
                    .as_i64()
                    .map_or("—".into(), |r| r.to_string())
            ),
            None => "—".into(),
        };
        let peak = v["peak"]["tier"].as_u64().map_or("—", tier_name);
        let prev = v["prevActTier"].as_u64().map_or("—", tier_name);
        let num = |k: &str, d: usize| {
            v[k].as_f64()
                .map_or("—".to_string(), |x| format!("{x:.d$}"))
        };
        let pct = |k: &str| {
            v[k].as_f64()
                .map_or("—".to_string(), |x| format!("{:.0}%", x * 100.0))
        };
        let last5: String = v["last5"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| {
                        e["result"]
                            .as_str()
                            .unwrap_or("?")
                            .chars()
                            .next()
                            .unwrap_or('?')
                            .to_ascii_uppercase()
                    })
                    .collect()
            })
            .unwrap_or_else(|| "—".into());
        println!(
            "{:<5} {:<6} {:<34} lvl {:<4} {:<16} peak {:<12} prev {:<12} K/D {:<5} HS {:<5} win {:<5} last5 {:<5}{}{}",
            if c.is_self { "ME" } else { &c.puuid[33..] },
            match c.team { Team::Ally => "ally", Team::Enemy => "enemy" },
            name,
            v["level"].as_u64().map_or("—".into(), |l| l.to_string()),
            rank,
            peak,
            prev,
            num("kd", 2),
            pct("hsPct"),
            pct("actWinrate"),
            last5,
            c.party.as_ref().map_or(String::new(), |p| format!(" party:{p:?}")),
            c.encounters.as_ref().map_or(String::new(), |e| format!(" ⟲{e:?}")),
        );
    }
}

fn write_out(label: &str, live: &LiveState) {
    if let Ok(dir) = std::env::var("OPD1_REPLAY_OUT") {
        std::fs::create_dir_all(&dir).unwrap();
        let path = std::path::Path::new(&dir).join(format!("{label}.live.json"));
        std::fs::write(path, serde_json::to_string_pretty(live).unwrap()).unwrap();
    }
}

/// The hidden-name rules on a live roster: an incognito player (not the user)
/// shows `Hidden Player`, the agent name or a remembered name, never a
/// visible Riot ID; the user's own card always shows the user's name.
fn check_names(label: &str, live: &LiveState, incognito: &HashSet<String>) {
    for c in &live.players {
        if c.is_self {
            assert!(
                matches!(c.name, Field::Value(DisplayName::Visible { .. })),
                "{label}: the user's own card shows their name, got {:?}",
                c.name
            );
        } else if incognito.contains(&c.puuid) {
            assert!(
                !matches!(c.name, Field::Value(DisplayName::Visible { .. })),
                "{label}: incognito {} shown by name",
                c.puuid
            );
        }
    }
}

/// R218: the captured match's two enemy duos. One shared its newest game
/// (same team, same party id); the other's newest game was a 1v1 custom
/// game, opposite sides with one party id — missed before R218. The
/// user's own duo is never marked, and nobody else is linked.
fn check_parties(label: &str, live: &LiveState) {
    let mut groups: HashMap<u8, Vec<&PlayerCard>> = HashMap::new();
    for c in &live.players {
        if let Some(p) = &c.party {
            groups.entry(p.group).or_default().push(c);
        }
    }
    assert_eq!(groups.len(), 2, "{label}: two parties, got {groups:?}");
    for (g, members) in &groups {
        assert_eq!(members.len(), 2, "{label}: group {g} is a duo");
        for c in members {
            assert_eq!(c.team, Team::Enemy, "{label}: enemy duos");
            assert!(c.party.as_ref().unwrap().confirmed, "{label}: party id");
        }
    }
}

/// The Riot requests one stage made, by kind (the request audit of
/// 2026-12-09): what a real roster costs, printed with `--nocapture`.
fn report_requests(label: &str, reqs: &[Request]) {
    let mut by: std::collections::BTreeMap<String, usize> = Default::default();
    for r in reqs {
        let p = r.url.path();
        let kind = if p.starts_with("/mmr/") && p.ends_with("/competitiveupdates") {
            let end = r
                .url
                .query_pairs()
                .find(|(k, _)| k == "endIndex")
                .map_or(String::new(), |(_, v)| v.into_owned());
            format!("competitiveupdates(0..{end})")
        } else if p.starts_with("/match-history/") {
            let end = r
                .url
                .query_pairs()
                .find(|(k, _)| k == "endIndex")
                .map_or(String::new(), |(_, v)| v.into_owned());
            format!("match-history(0..{end})")
        } else {
            let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
            match parts.as_slice() {
                ["mmr", ..] => "mmr".into(),
                ["match-details", ..] => "match-details".into(),
                [first, "v1", second, ..] => format!("{first}/{second}"),
                [first, ..] => (*first).to_string(),
                [] => "?".into(),
            }
        };
        *by.entry(kind).or_default() += 1;
    }
    println!(
        "{label} requests: {}",
        by.iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

#[tokio::test]
async fn replay_real_capture_through_every_stage() {
    let stages: Vec<Bundle> = ["1-menus", "2-deathmatch", "3-competitive", "4-agentselect"]
        .into_iter()
        .map(Bundle::load)
        .collect();
    let names = known_names(&stages);
    let replay = Arc::new(Mutex::new(Replay {
        stages,
        current: 0,
        asks: Vec::new(),
        names,
    }));

    let h = harness().await;
    // Priority 1 puts every captured answer in front of the harness's own
    // stand-in routes (only the token stays theirs).
    let served = replay.clone();
    Mock::given(path_regex(
        r"^/(chat|content-service|personalization|store|parties|pregame|core-game|mmr|match-history|match-details|name-service)/",
    ))
    .respond_with(move |req: &Request| served.lock().unwrap().answer(req))
    .with_priority(1)
    .mount(&h.server)
    .await;

    let mut poller = Poller::new(h.st.clone());
    poller.on_connected(h.session.clone()).await;
    h.st.refresh_content().await;
    let act =
        h.st.current_act()
            .expect("Riot's content gives the current act");
    println!(
        "current act from the capture: {} {} ({})",
        act.episode_name, act.name, act.id
    );

    let expect: [(Stage, Option<usize>); 4] = [
        (Stage::Menus, None),
        // Deathmatch is shown as the Lobby view (roster.rs, R41).
        (Stage::Menus, None),
        (Stage::Ingame, Some(10)),
        (Stage::Pregame, Some(5)),
    ];
    let mut incognito_by_stage: HashMap<String, HashSet<String>> = HashMap::new();
    for (i, (stage, cards)) in expect.into_iter().enumerate() {
        let (label, blob, incognito) = {
            let mut r = replay.lock().unwrap();
            r.current = i;
            let b = &r.stages[i];
            (b.label.clone(), b.blob(), incognito_in(b))
        };
        let seen = h.server.received_requests().await.unwrap_or_default().len();
        poller.presence_tick(&h.session).await.unwrap();
        let live = settle(&h, &label).await;
        report(&label, &live);
        report_requests(
            &label,
            &h.server.received_requests().await.unwrap_or_default()[seen..],
        );
        write_out(&label, &live);

        let mp = &blob["matchPresenceData"];
        assert_eq!(live.stage, stage, "{label}: presence {mp}");
        if let Some(n) = cards {
            assert_eq!(live.players.len(), n, "{label}: roster size");
        }
        let me = live
            .players
            .iter()
            .find(|c| c.is_self)
            .expect("the self card");
        assert_eq!(
            live.players.iter().filter(|c| c.is_self).count(),
            1,
            "{label}: one self card"
        );
        // R100: the user's own level shows in every stage, although Riot
        // sends it as 0 in Agent Select and In Game when it is hidden.
        assert!(
            matches!(me.level, Field::Value(l) if l > 0),
            "{label}: own level {:?}",
            me.level
        );
        check_names(&label, &live, &incognito);
        if stage == Stage::Ingame {
            let allies = live.players.iter().filter(|c| c.team == Team::Ally).count();
            assert_eq!(allies, 5, "{label}: 5 allies");
            check_parties(&label, &live);
        }
        incognito_by_stage.insert(label, incognito);
    }

    // R150: no live-incognito player's name was asked while their match was on screen.
    let asks = replay.lock().unwrap().asks.clone();
    for (label, asked) in &asks {
        let hidden = &incognito_by_stage.get(label).cloned().unwrap_or_default();
        let leaked: Vec<&String> = asked.iter().filter(|p| hidden.contains(*p)).collect();
        assert!(
            leaked.is_empty(),
            "{label}: asked name-service for incognito {leaked:?}"
        );
    }
    println!(
        "\nname-service asks: {}",
        asks.iter()
            .map(|(l, a)| format!("{l}: {}", a.len()))
            .collect::<Vec<_>>()
            .join(", ")
    );
}
