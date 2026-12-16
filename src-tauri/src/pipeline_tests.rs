//! The real sync pipeline (`sync.rs` + `state.rs` + `store.rs`) against a
//! mock Riot client (wiremock) and an in-memory DB: request counts for a
//! cold vs a warm DB ("sync, don't refetch"), hidden players never sent
//! to name-service, hidden names shown only when remembered from the
//! user's own matches, and failed calls settling to `null` instead of a
//! skeleton. The poll loop's timing itself isn't tested here (by plan);
//! its decisions are, in `roster.rs`.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use opd1_core::db::open_db;
use opd1_core::db::repo::{
    CompUpdateRow, HistoryEntry, Match, MatchPlayer, MatchTeam, MmrSnapshot, Repo,
};
use opd1_core::model::{
    DisplayName, EncounterCount, Field, LiveState, MatchDetailsView, PlayerDetails,
    RememberedSource, Team,
};
use opd1_core::presence::Stage;
use opd1_core::stats::Act;
use opd1_riot::assets::AssetCache;
use opd1_riot::endpoints::PlayerMmrResponse;
use opd1_riot::session::{ConnectOverrides, RiotSession};

use crate::roster::RosterPlayer;
use crate::state::{lock, now_ms, AppState, EventSink, Slot};
use crate::store::{load_player_db, save_player, trim_mmr, PlayerDb, PlayerUpdate};
use crate::sync::{fetch_self_name, run_worker, sync_player};

pub(crate) const ME: &str = "aaaaaaaa-0000-0000-0000-000000000001";
const HIDDEN: &str = "bbbbbbbb-0000-0000-0000-000000000002";
pub(crate) const OTHER: &str = "cccccccc-0000-0000-0000-000000000003";
/// Incognito, and never in a match with ME: their name is only in the DB
/// from someone else's match (a known name from another match, R145).
const STRANGER: &str = "dddddddd-0000-0000-0000-000000000004";
/// OTHER's teammate in the party-mark tests.
const MATE: &str = "eeeeeeee-0000-0000-0000-000000000005";
pub(crate) const ACT: &str = "act-current";
/// valorant-api's Split: the map the remembered-name tests play on.
const SPLIT_PATH: &str = "/Game/Maps/Bonsai/Bonsai";
const SPLIT_UUID: &str = "d960549e-485c-e861-8d71-aa9d1aed12a2";
/// valorant-api's Reaver Vandal (`weapon_skin_reaver_vandal.json`, captured
/// from the live API), its red chroma and its Premium content tier.
const REAVER: &str = "30388628-42f0-606c-82c0-73ad43de997f";
const REAVER_RED: &str = "b2a065c0-4632-ccaa-f496-7681dc2a6185";
const TIER_PREMIUM: &str = "60bca009-4182-7998-dee7-b8a2558dc369";

#[derive(Default)]
struct Recorder {
    live: Mutex<Vec<LiveState>>,
    details: Mutex<Vec<PlayerDetails>>,
    matches: Mutex<Vec<MatchDetailsView>>,
    metas: Mutex<Vec<opd1_riot::assets::Meta>>,
    my_stats: Mutex<Vec<opd1_core::model::MyStats>>,
    /// The next `"mystats"` emission panics (once): a push task that dies.
    panic_on_my_stats: std::sync::atomic::AtomicBool,
    /// R189: every `"status"` emission.
    statuses: Mutex<Vec<opd1_core::wire::AppStatus>>,
    /// R216: every `"moreInfo"` emission.
    more_info: Mutex<Vec<opd1_core::wire::MoreInfoMap>>,
}

struct Sink(Arc<Recorder>);

impl EventSink for Sink {
    fn live(&self, state: &LiveState) {
        self.0.live.lock().unwrap().push(state.clone());
    }
    fn details(&self, details: &PlayerDetails) {
        self.0.details.lock().unwrap().push(details.clone());
    }
    fn match_view(&self, view: &MatchDetailsView) {
        self.0.matches.lock().unwrap().push(view.clone());
    }
    fn meta(&self, meta: &opd1_riot::assets::Meta) {
        self.0.metas.lock().unwrap().push(meta.clone());
    }
    fn my_stats(&self, stats: &opd1_core::model::MyStats) {
        if self
            .0
            .panic_on_my_stats
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            panic!("the sink panicked");
        }
        self.0.my_stats.lock().unwrap().push(stats.clone());
    }
    fn status(&self, status: &opd1_core::wire::AppStatus) {
        self.0.statuses.lock().unwrap().push(status.clone());
    }
    fn more_info(&self, states: &opd1_core::wire::MoreInfoMap) {
        self.0.more_info.lock().unwrap().push(states.clone());
    }
}

fn comp_updates(matches: &[(&str, i64, i64)]) -> Value {
    json!({
        "Subject": ME,
        "Matches": matches.iter().map(|(id, start, rr)| json!({
            "MatchID": id, "MapID": "/Game/Maps/Ascent/Ascent", "SeasonID": ACT,
            "MatchStartTime": start, "TierAfterUpdate": 15, "TierBeforeUpdate": 15,
            "RankedRatingAfterUpdate": 42, "RankedRatingBeforeUpdate": 42 - rr,
            "RankedRatingEarned": rr
        })).collect::<Vec<_>>()
    })
}

pub(crate) fn details(match_id: &str, queue: &str, start: i64) -> Value {
    json!({
        "matchInfo": {
            "matchId": match_id, "mapId": "/Game/Maps/Ascent/Ascent",
            "gameStartMillis": start, "queueId": queue,
            "isRanked": queue == "competitive", "completionState": "Completed"
        },
        "players": [
            {"subject": ME, "gameName": "Me", "tagLine": "TAG", "teamId": "Blue",
             "partyId": "p", "characterId": "agent-me",
             "stats": {"score": 1, "roundsPlayed": 20, "kills": 20, "deaths": 10, "assists": 3}},
            // Post-match details carry a hidden player's real name — ME
            // played this match, so it's the "remembered" name (CLAUDE.md's
            // hidden-name exception), shown in its own style.
            {"subject": HIDDEN, "gameName": "SecretName", "tagLine": "HID", "teamId": "Red",
             "partyId": "q", "characterId": "agent-h",
             "stats": {"score": 1, "roundsPlayed": 20, "kills": 5, "deaths": 15, "assists": 1}}
        ],
        "teams": [
            {"teamId": "Blue", "won": true, "roundsWon": 13},
            {"teamId": "Red", "won": false, "roundsWon": 7}
        ],
        "roundResults": []
    })
}

fn mmr() -> Value {
    json!({
        "Subject": ME,
        "QueueSkills": {"competitive": {"SeasonalInfoBySeasonID": {ACT: {
            "SeasonID": ACT, "CompetitiveTier": 15, "RankedRating": 42,
            "NumberOfWins": 6, "NumberOfGames": 10, "WinsByTier": {"15": 4}
        }}}}
    })
}

async fn get(server: &MockServer, p: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

/// Mounts the local-client endpoints `connect()` needs and ME's remote
/// endpoints: comp updates (m1), history (m1 + a deathmatch m2), details
/// for both, MMR, names.
async fn mock_riot(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/entitlements/v1/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "accessToken": "a", "entitlements": [], "issuer": "i", "subject": ME, "token": "t"
        })))
        .mount(server)
        .await;

    let comp = format!("/mmr/v1/players/{ME}/competitiveupdates");
    // The first two syncs see one competitive match…
    Mock::given(method("GET"))
        .and(path(comp.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(comp_updates(&[("m1", 1_000, 21)])))
        .up_to_n_times(2)
        .mount(server)
        .await;
    // …then a new one (m3) lands.
    get(
        server,
        &comp,
        comp_updates(&[("m3", 3_000, -18), ("m1", 1_000, 21)]),
    )
    .await;

    get(
        server,
        &format!("/match-history/v1/history/{ME}"),
        json!({"Subject": ME, "History": [
            {"MatchID": "m1", "GameStartTime": 1_000, "QueueID": "competitive"},
            {"MatchID": "m2", "GameStartTime": 2_000, "QueueID": "deathmatch"}
        ]}),
    )
    .await;
    get(
        server,
        "/match-details/v1/matches/m1",
        details("m1", "competitive", 1_000),
    )
    .await;
    get(
        server,
        "/match-details/v1/matches/m2",
        details("m2", "deathmatch", 2_000),
    )
    .await;
    get(
        server,
        "/match-details/v1/matches/m3",
        details("m3", "competitive", 3_000),
    )
    .await;
    get(server, &format!("/mmr/v1/players/{ME}"), mmr()).await;

    // The user's own Riot ID comes from the local chat session (R43)…
    get(
        server,
        "/chat/v1/session",
        json!({"federated": true, "game_name": "Me", "game_tag": "TAG", "loaded": true,
               "name": "", "pid": "", "puuid": ME, "region": "eu", "resource": "", "state": "connected"}),
    )
    .await;
    // The user's own presence says the menus unless a test mounts its own
    // (any priority above this one wins): the names fill sends only on that
    // proof (review 2026-12 H2).
    {
        use base64::engine::general_purpose::STANDARD as BASE64;
        use base64::Engine as _;
        let private = BASE64.encode(json!({"sessionLoopState": "MENUS"}).to_string());
        Mock::given(method("GET"))
            .and(path("/chat/v4/presences"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "presences": [{"puuid": ME, "product": "valorant", "private": private}]
            })))
            .with_priority(200)
            .mount(server)
            .await;
    }
    // …name-service only ever answers for other visible players.
    Mock::given(method("PUT"))
        .and(path("/name-service/v2/players"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"DisplayName": "", "Subject": OTHER, "GameName": "Other", "TagLine": "OTH"}
        ])))
        .mount(server)
        .await;

    // Every HIDDEN / OTHER call fails: their cards must settle to `—`.
    for p in [
        format!("/mmr/v1/players/{HIDDEN}/competitiveupdates"),
        format!("/match-history/v1/history/{HIDDEN}"),
        format!("/mmr/v1/players/{HIDDEN}"),
        format!("/mmr/v1/players/{OTHER}/competitiveupdates"),
        format!("/match-history/v1/history/{OTHER}"),
        format!("/mmr/v1/players/{OTHER}"),
    ] {
        Mock::given(method("GET"))
            .and(path(p.as_str()))
            .respond_with(ResponseTemplate::new(500))
            .mount(server)
            .await;
    }
}

fn write_client_files(dir: &Path, port: u16) {
    let cfg = dir.join("Riot Games").join("Riot Client").join("Config");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(
        cfg.join("lockfile"),
        format!("Riot Client:1:{port}:pw:http"),
    )
    .unwrap();
    let logs = dir.join("VALORANT").join("Saved").join("Logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("ShooterGame.log"),
        "https://pd.eu.a.pvp.net/account-xp/v1/players/x\nhttps://glz-eu-1.eu.a.pvp.net/x\n",
    )
    .unwrap();
}

pub(crate) struct Harness {
    /// The DB file when the harness was built `with_db_file`, else the DB
    /// is in memory.
    db_path: Option<std::path::PathBuf>,
    pub(crate) server: MockServer,
    /// valorant-api. No routes are mounted until a test calls
    /// [`mount_asset_tables`], so it answers 404: the asset tables stay
    /// unloaded and every map id resolves to `None`.
    pub(crate) assets_server: MockServer,
    _dir: tempfile::TempDir,
    pub(crate) session: Arc<RiotSession>,
    pub(crate) st: Arc<AppState>,
    rec: Arc<Recorder>,
}

impl Harness {
    /// Every `"live"` event the sink has received, oldest first.
    pub(crate) fn live_events(&self) -> Vec<LiveState> {
        self.rec.live.lock().unwrap().clone()
    }

    /// R189: every `"status"` event the sink has received, oldest first.
    pub(crate) fn status_events(&self) -> Vec<opd1_core::wire::AppStatus> {
        self.rec.statuses.lock().unwrap().clone()
    }

    /// R216: every `"moreInfo"` event the sink has received, oldest first.
    pub(crate) fn more_info_events(&self) -> Vec<opd1_core::wire::MoreInfoMap> {
        self.rec.more_info.lock().unwrap().clone()
    }
}

/// A second session on the harness's mock Riot client whose `other`-family
/// in-call wait is `max` instead of 10 s (R160), so a hold the session
/// refuses (`RiotError::Held`) can be short in a test.
pub(crate) async fn session_with_other_wait(h: &Harness, max: Duration) -> Arc<RiotSession> {
    Arc::new(
        RiotSession::connect_with_overrides(
            h._dir.path(),
            ConnectOverrides {
                pd_base: Some(h.server.uri()),
                glz_base: Some(h.server.uri()),
                valorant_api_base: Some(h.server.uri()),
                ..Default::default()
            },
        )
        .await
        .expect("connect to the mock client")
        .with_global_rate(1_000.0)
        .with_other_max_wait(max),
    )
}

pub(crate) async fn harness() -> Harness {
    build_harness(false).await
}

/// A harness whose DB is a file, so a second `AppState` can open the same
/// DB (a restart).
async fn harness_with_db_file() -> Harness {
    build_harness(true).await
}

/// A session against the mock Riot client whose lockfile is under `dir` and
/// whose remote services (pd, glz, valorant-api) all answer at `uri`. The one
/// place the tests' rate override lives: the production 10 rps would make the
/// backfill tests (hundreds of requests) take half a minute; the bucket
/// itself is tested in `opd1-riot`.
pub(crate) async fn connect_mock_session(dir: &Path, uri: &str) -> Arc<RiotSession> {
    let session = RiotSession::connect_with_overrides(
        dir,
        ConnectOverrides {
            pd_base: Some(uri.to_string()),
            glz_base: Some(uri.to_string()),
            valorant_api_base: Some(uri.to_string()),
            ..Default::default()
        },
    )
    .await
    .expect("connect to the mock client")
    .with_global_rate(1_000.0);
    Arc::new(session)
}

async fn build_harness(db_file: bool) -> Harness {
    let server = MockServer::start().await;
    mock_riot(&server).await;
    let dir = tempfile::tempdir().unwrap();
    write_client_files(dir.path(), server.address().port());
    let session = connect_mock_session(dir.path(), &server.uri()).await;

    let rec = Arc::new(Recorder::default());
    let db_path = db_file.then(|| dir.path().join("opd1.sqlite"));
    let repo = Repo::new(open_db(db_path.as_deref().unwrap_or(Path::new(":memory:"))).unwrap());
    // No asset tables until a test mounts them: map ids resolve to None,
    // never to a path.
    let assets_server = MockServer::start().await;
    let assets = AssetCache::with_base(dir.path().join("assets"), assets_server.uri());
    let st = Arc::new(AppState::new(
        Box::new(Sink(rec.clone())),
        repo,
        assets,
        dir.path().join("debug"),
        Some(ME.into()),
    ));
    let now = now_ms();
    st.set_acts_for_test(vec![Act {
        id: ACT.into(),
        name: "ACT V".into(),
        episode_name: "V26".into(),
        start_ms: now - 30 * 86_400_000,
        end_ms: now + 30 * 86_400_000,
    }]);
    Harness {
        db_path,
        server,
        assets_server,
        _dir: dir,
        session,
        st,
        rec,
    }
}

async fn count(server: &MockServer, verb: &str, p: &str) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r: &&Request| r.method.as_str() == verb && r.url.path() == p)
        .count()
}

/// Mounts minimal valorant-api tables (`crate::state::AppState::ensure_tables`
/// then loads them): Split as the only map, one act (`ACT`) that spans every
/// stored match, and one tier.
pub(crate) async fn mount_asset_tables(server: &MockServer) {
    get(
        server,
        "/v1/version",
        json!({"status": 200, "data": {"version": "test-1"}}),
    )
    .await;
    get(
        server,
        "/v1/agents",
        json!({"status": 200, "data": [{
            "uuid": "aaaa1111-0000-0000-0000-000000000001", "displayName": "Gekko",
            "displayIcon": format!("{}/img/agent.png", server.uri())
        }]}),
    )
    .await;
    get(
        server,
        "/v1/maps",
        json!({"status": 200, "data": [{
            "uuid": SPLIT_UUID, "displayName": "Split", "mapUrl": SPLIT_PATH,
            "listViewIcon": format!("{}/img/map-list.png", server.uri()),
            "splash": format!("{}/img/map-splash.png", server.uri())
        }]}),
    )
    .await;
    get(
        server,
        "/v1/competitivetiers",
        json!({"status": 200, "data": [{
            "assetObjectName": "Episode1_CompetitiveTierDataTable",
            "tiers": [{"tier": 15, "tierName": "PLATINUM 1", "color": "4f514fff",
                       "largeIcon": format!("{}/img/tier.png", server.uri())}]
        }]}),
    )
    .await;
    get(
        server,
        "/v1/contenttiers",
        json!({"status": 200, "data": [{
            "uuid": TIER_PREMIUM, "displayName": "Premium Edition",
            "displayIcon": format!("{}/img/content-tier.png", server.uri())
        }]}),
    )
    .await;
    get(
        server,
        "/v1/seasons",
        json!({"status": 200, "data": [
            {"uuid": "episode-1", "displayName": "EPISODE 1", "title": null, "type": null,
             "startTime": "2020-01-01T00:00:00Z", "endTime": "2099-01-01T00:00:00Z",
             "parentUuid": null},
            {"uuid": ACT, "displayName": "ACT I", "title": null,
             "type": "EAresSeasonType::Act",
             "startTime": "2020-01-01T00:00:00Z", "endTime": "2099-01-01T00:00:00Z",
             "parentUuid": "episode-1"}
        ]}),
    )
    .await;
}

#[tokio::test]
async fn warm_db_skips_known_details_and_unchanged_mmr() {
    let h = harness().await;
    let comp = format!("/mmr/v1/players/{ME}/competitiveupdates");
    let mmr_path = format!("/mmr/v1/players/{ME}");

    // Cold: everything is fetched once.
    sync_player(&h.st, &h.session, ME).await.unwrap();
    assert_eq!(count(&h.server, "GET", &comp).await, 1);
    assert_eq!(
        count(&h.server, "GET", "/match-details/v1/matches/m1").await,
        1
    );
    assert_eq!(
        count(&h.server, "GET", "/match-details/v1/matches/m2").await,
        1
    );
    assert_eq!(count(&h.server, "GET", &mmr_path).await, 1);

    // Warm, nothing new: only the two cheap list calls.
    sync_player(&h.st, &h.session, ME).await.unwrap();
    assert_eq!(count(&h.server, "GET", &comp).await, 2);
    assert_eq!(
        count(&h.server, "GET", &format!("/match-history/v1/history/{ME}")).await,
        2
    );
    assert_eq!(
        count(&h.server, "GET", "/match-details/v1/matches/m1").await,
        1
    );
    assert_eq!(
        count(&h.server, "GET", "/match-details/v1/matches/m2").await,
        1
    );
    assert_eq!(
        count(&h.server, "GET", &mmr_path).await,
        1,
        "no new comp match → no MMR call"
    );

    // A new competitive match: only its details + one MMR refresh.
    sync_player(&h.st, &h.session, ME).await.unwrap();
    assert_eq!(
        count(&h.server, "GET", "/match-details/v1/matches/m3").await,
        1
    );
    assert_eq!(
        count(&h.server, "GET", "/match-details/v1/matches/m1").await,
        1
    );
    assert_eq!(count(&h.server, "GET", &mmr_path).await, 2);

    let stored: i64 =
        h.st.db(|repo| {
            repo.conn()
                .query_row("SELECT COUNT(*) FROM matches", [], |r| r.get(0))
        })
        .await
        .unwrap();
    assert_eq!(stored, 3);
    // Every sync ran the comp-updates query with the right window.
    let first = h
        .server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.url.path() == comp)
        .unwrap();
    let q = first.url.query().unwrap_or_default().to_string();
    assert!(
        q.contains("startIndex=0") && q.contains("endIndex=5") && q.contains("queue=competitive")
    );
}

pub(crate) fn roster(puuid: &str, incognito: bool) -> RosterPlayer {
    RosterPlayer {
        puuid: puuid.into(),
        team_id: if puuid == ME { "Blue" } else { "Red" }.into(),
        team: if puuid == ME { Team::Ally } else { Team::Enemy },
        is_self_party: puuid == ME,
        incognito,
        hide_account_level: false,
        account_level: 100,
        card_id: "card".into(),
        character_id: "agent".into(),
        selection_state: "locked".into(),
        live_tier: None,
    }
}

/// A competitive match of the current act that ME did not play: HIDDEN and
/// STRANGER as teammates, with names (as someone else's match history would
/// carry them, the tag "LEAK") — so each is in the other's Top Teammates and
/// each has a known name from another match (R145).
async fn store_foreign_match(st: &AppState) -> i64 {
    let start = now_ms() - 60_000;
    store_foreign_match_at(st, start).await;
    start
}

/// [`store_foreign_match`] at a chosen start (epoch ms).
async fn store_foreign_match_at(st: &AppState, start_ms: i64) {
    let player = |puuid: &str, name: &str| MatchPlayer {
        puuid: puuid.into(),
        team_id: "Blue".into(),
        party_id: None,
        agent_id: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        score: 0,
        rounds: None,
        hs: 0,
        bs: 0,
        ls: 0,
        game_name: Some(name.into()),
        tag_line: Some("LEAK".into()),
        competitive_tier: None,
        damage: None,
    };
    let m = Match {
        match_id: "m-foreign".into(),
        map_id: "/Game/Maps/Ascent/Ascent".into(),
        queue_id: "competitive".into(),
        start_ms,
        winning_team: None,
        is_ranked: false,
        rounds_played: None,
        game_length_ms: None,
    };
    let players = vec![player(HIDDEN, "SecretName"), player(STRANGER, "LeakedName")];
    st.db(move |repo| repo.upsert_match(&m, &[], &players))
        .await
        .unwrap();
}

#[tokio::test]
async fn worker_names_only_visible_players_and_settles_failures() {
    let h = harness().await;
    let foreign_start = store_foreign_match(&h.st).await;
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Ingame;
        live.slots = vec![
            Slot {
                roster: roster(ME, false),
                db: PlayerDb::default(),
            },
            Slot {
                roster: roster(HIDDEN, true),
                db: PlayerDb::default(),
            },
            Slot {
                roster: roster(OTHER, false),
                db: PlayerDb::default(),
            },
            Slot {
                roster: roster(STRANGER, true),
                db: PlayerDb::default(),
            },
        ];
    }
    fetch_self_name(&h.st, &h.session).await.unwrap();
    let id = lock(&h.st.live).try_start_worker().expect("work pending");
    run_worker(h.st.clone(), h.session.clone(), id).await;
    assert!(!lock(&h.st.live).worker_running(), "claim released on exit");

    // Exactly one name-service call: the other visible player only —
    // never the hidden player, never the user (R43).
    let puts: Vec<Request> = h
        .server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.method.as_str() == "PUT")
        .collect();
    assert_eq!(puts.len(), 1);
    let body = String::from_utf8(puts[0].body.clone()).unwrap();
    assert!(body.contains(OTHER));
    assert!(
        !body.contains(HIDDEN) && !body.contains(STRANGER),
        "a hidden player's name must never be requested"
    );
    assert!(!body.contains(ME), "the user is never sent to name-service");

    let emitted = h.rec.live.lock().unwrap().clone();
    assert!(emitted.len() >= 2, "re-emits as each player completes");
    let last = emitted.last().unwrap();
    let me = &last.players[0];
    assert_eq!(
        me.name,
        Field::Value(DisplayName::Visible {
            name: "Me".into(),
            tag: "TAG".into()
        })
    );
    assert!(matches!(me.rank, Field::Value(r) if r.tier == 15 && r.rr == Some(42)));
    assert_eq!((me.party, me.encounters), (None, None));
    assert!(matches!(me.last5, Field::Value(ref v) if v.len() == 1));
    assert_eq!(me.kd, Field::Value(2.0));

    let other = &last.players[2];
    assert_eq!(
        other.name,
        Field::Value(DisplayName::Visible {
            name: "Other".into(),
            tag: "OTH".into()
        })
    );

    assert_eq!(other.encounters, None, "never met: no badge");

    // HIDDEN played m1 (competitive) + m2 (a Deathmatch) against ME, and
    // also a newer match ME did not play (R145: any stored match is a
    // known-name source, newest first): the newest row's name is remembered,
    // marked as from another match, and the badge counts only the
    // competitive matches shared with ME (R156): m1.
    let hidden = &last.players[1];
    assert_eq!(
        hidden.name,
        Field::Value(DisplayName::Remembered {
            name: "SecretName".into(),
            tag: "LEAK".into(),
            source: RememberedSource::OtherMatch,
            // The asset tables aren't loaded, so its map has no uuid.
            from_map_id: None,
            from_start_ms: Some(foreign_start),
        })
    );
    assert_eq!(
        hidden.encounters,
        Some(EncounterCount {
            with: 0,
            against: 1
        })
    );
    assert_eq!(hidden.party, None, "no synced history: no party link");

    // STRANGER never met ME; their name is only in a match ME didn't play.
    // R145: still a known name, from another match.
    let stranger = &last.players[3];
    assert_eq!(
        stranger.name,
        Field::Value(DisplayName::Remembered {
            name: "LeakedName".into(),
            tag: "LEAK".into(),
            source: RememberedSource::OtherMatch,
            from_map_id: None,
            from_start_ms: Some(foreign_start),
        })
    );
    assert_eq!(stranger.encounters, None);
    // All of HIDDEN's own calls failed: the MMR fields are `—`, never a
    // stuck skeleton…
    let json = serde_json::to_value(hidden).unwrap();
    for key in ["rank", "prevActTier", "peak", "actWinrate"] {
        assert_eq!(
            json.get(key),
            Some(&Value::Null),
            "{key} must settle to null"
        );
    }
    // …while the competitive matches already in the DB (m1 with ME, and
    // the foreign one) still fill their last-5 — every non-name field
    // stays visible.
    assert!(matches!(hidden.last5, Field::Value(ref v) if v.len() == 2));
    assert_eq!(hidden.kd, Field::Value(5.0 / 15.0));

    // Player Details for ME: recent from the DB; no encounters with self.
    let d = crate::details::build(&h.st, ME).await.unwrap();
    assert_eq!(d.recent.len(), 1);
    assert_eq!(d.recent[0].rr_earned, Some(21));
    assert_eq!(
        d.recent[0].map_id, "",
        "unknown map → empty id, never the Riot path"
    );
    assert!(d.encounters.is_empty());
    // Details for the hidden enemy: the one encounter is m1 (m2, a
    // Deathmatch, is none: R156), their card keeps the remembered name, and
    // STRANGER (their teammate in the foreign match, hidden on screen) is in
    // Top Teammates by the same rule as their own card (R145).
    let d = crate::details::build(&h.st, HIDDEN).await.unwrap();
    assert_eq!(d.encounters.len(), 1);
    assert_eq!(d.encounters[0].match_id, "m1");
    assert!(d.encounters.iter().all(|e| !e.with));
    assert!(matches!(
        d.card.name,
        Field::Value(DisplayName::Remembered { .. })
    ));
    assert_eq!(d.top_teammates.len(), 1);
    assert_eq!(d.top_teammates[0].puuid, STRANGER);
    assert_eq!(
        d.top_teammates[0].name,
        DisplayName::Remembered {
            name: "LeakedName".into(),
            tag: "LEAK".into(),
            source: RememberedSource::OtherMatch,
            from_map_id: None,
            from_start_ms: Some(foreign_start),
        }
    );

    // STRANGER's details: HIDDEN (hidden on screen) as a teammate shows
    // their newest known name, from the foreign match.
    let d = crate::details::build(&h.st, STRANGER).await.unwrap();
    assert_eq!(d.top_teammates.len(), 1);
    assert_eq!(
        d.top_teammates[0].name,
        DisplayName::Remembered {
            name: "SecretName".into(),
            tag: "LEAK".into(),
            source: RememberedSource::OtherMatch,
            from_map_id: None,
            from_start_ms: Some(foreign_start),
        }
    );
}

// ---------------------------------------------------------------------
// Task 14: isSelf, remembered-name source, act wins/games
// ---------------------------------------------------------------------

fn player_row(puuid: &str, team: &str, name: &str, tag: &str) -> MatchPlayer {
    MatchPlayer {
        puuid: puuid.into(),
        team_id: team.into(),
        party_id: None,
        agent_id: None,
        kills: 0,
        deaths: 0,
        assists: 0,
        score: 0,
        rounds: None,
        hs: 0,
        bs: 0,
        ls: 0,
        game_name: Some(name.into()),
        tag_line: Some(tag.into()),
        competitive_tier: None,
        damage: None,
    }
}

/// ME and HIDDEN played a match on Split together (so HIDDEN's name as the
/// match showed it is "remembered"); returns the match's start.
async fn store_split_match(st: &AppState) -> i64 {
    let start = now_ms() - 120_000;
    let m = Match {
        match_id: "m-split".into(),
        map_id: SPLIT_PATH.into(),
        queue_id: "unrated".into(),
        start_ms: start,
        winning_team: None,
        is_ranked: false,
        rounds_played: None,
        game_length_ms: None,
    };
    let players = vec![
        player_row(ME, "Blue", "Me", "TAG"),
        player_row(HIDDEN, "Red", "SecretName", "HID"),
    ];
    st.db(move |repo| repo.upsert_match(&m, &[], &players))
        .await
        .unwrap();
    start
}

/// `puuid`'s DB bundle, as the poll loop loads it for a slot.
async fn slot_for(st: &AppState, puuid: &str, incognito: bool) -> Slot {
    let p = puuid.to_string();
    let db = st
        .db(move |repo| load_player_db(repo, Some(ME), &p))
        .await
        .unwrap();
    Slot {
        roster: roster(puuid, incognito),
        db,
    }
}

pub(crate) fn card_json(st: &AppState, puuid: &str) -> Value {
    let state = st.live_state();
    let card = state
        .players
        .iter()
        .find(|c| c.puuid == puuid)
        .expect("card on screen");
    serde_json::to_value(card).unwrap()
}

#[tokio::test]
async fn self_card_is_self_and_others_not() {
    let h = harness().await;
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Ingame;
        live.slots = vec![
            Slot {
                roster: roster(ME, false),
                db: PlayerDb::default(),
            },
            Slot {
                roster: roster(OTHER, false),
                db: PlayerDb::default(),
            },
            Slot {
                roster: roster(HIDDEN, true),
                db: PlayerDb::default(),
            },
        ];
    }
    h.st.publish();
    assert_eq!(card_json(&h.st, ME)["isSelf"], json!(true));
    assert_eq!(card_json(&h.st, OTHER)["isSelf"], json!(false));
    assert_eq!(card_json(&h.st, HIDDEN)["isSelf"], json!(false));
}

#[tokio::test]
async fn remembered_name_source_is_map_uuid() {
    let h = harness().await;
    let start = store_split_match(&h.st).await;
    {
        let slots = vec![
            slot_for(&h.st, ME, false).await,
            slot_for(&h.st, HIDDEN, true).await,
        ];
        let mut live = lock(&h.st.live);
        live.stage = Stage::Ingame;
        live.slots = slots;
    }

    // The asset tables aren't loaded: the source map is unknown, and the
    // Riot path never stands in for it.
    h.st.publish();
    let name = card_json(&h.st, HIDDEN)["name"].clone();
    assert_eq!(name["kind"], "remembered");
    assert_eq!(name["name"], "SecretName");
    assert_eq!(name["source"], "ownMatch", "the user played that match");
    assert_eq!(name["fromMapId"], Value::Null);
    assert_eq!(name["fromStartMs"], json!(start));
    assert!(!serde_json::to_string(&h.st.live_state())
        .unwrap()
        .contains("/Game/"));

    // With the tables: Split's valorant-api uuid.
    mount_asset_tables(&h.assets_server).await;
    h.st.ensure_tables(false).await.expect("tables load");
    h.st.publish();
    let name = card_json(&h.st, HIDDEN)["name"].clone();
    assert_eq!(name["fromMapId"], SPLIT_UUID);
    assert_eq!(name["fromStartMs"], json!(start));
    assert!(!serde_json::to_string(&h.st.live_state())
        .unwrap()
        .contains("/Game/"));
}

#[tokio::test]
async fn top3_remembered_source_is_map_uuid() {
    let h = harness().await;
    let start = store_split_match(&h.st).await;
    // HIDDEN and STRANGER are teammates in a competitive match of the
    // current act that ME did not play, older than the Split match: the
    // newest known name (R145) is the one from the user's own match.
    store_foreign_match_at(&h.st, now_ms() - 600_000).await;
    mount_asset_tables(&h.assets_server).await;
    h.st.ensure_tables(false).await.expect("tables load");
    {
        let slots = vec![
            slot_for(&h.st, ME, false).await,
            slot_for(&h.st, HIDDEN, true).await,
            slot_for(&h.st, STRANGER, false).await,
        ];
        let mut live = lock(&h.st.live);
        live.stage = Stage::Ingame;
        live.slots = slots;
    }
    h.st.publish();

    // STRANGER's Top 3: HIDDEN, hidden on screen and remembered from the
    // user's own Split match.
    let d = crate::details::build(&h.st, STRANGER).await.unwrap();
    assert_eq!(d.top_teammates.len(), 1);
    assert_eq!(d.top_teammates[0].puuid, HIDDEN);
    assert_eq!(
        d.top_teammates[0].name,
        DisplayName::Remembered {
            name: "SecretName".into(),
            tag: "HID".into(),
            source: RememberedSource::OwnMatch,
            from_map_id: Some(SPLIT_UUID.into()),
            from_start_ms: Some(start),
        }
    );
    let json = serde_json::to_string(&d).unwrap();
    assert!(!json.contains("/Game/"), "no Riot map path in {json}");
    assert!(
        !json.contains("LEAK"),
        "the older foreign name loses to the newer own one"
    );
}

#[tokio::test]
async fn player_details_card_carries_act_wins_games() {
    let h = harness().await;
    // OTHER is not on screen: a `players` row and a stored MMR snapshot are
    // all the DB has. 34 wins without placements, 39 with them, in 61 games.
    let resp: PlayerMmrResponse = serde_json::from_value(json!({
        "Subject": OTHER,
        "QueueSkills": {"competitive": {"SeasonalInfoBySeasonID": {ACT: {
            "SeasonID": ACT, "CompetitiveTier": 15, "RankedRating": 42,
            "NumberOfWins": 34, "NumberOfWinsWithPlacements": 39, "NumberOfGames": 61,
            "WinsByTier": {"15": 20}
        }}}}
    }))
    .unwrap();
    let snapshot = MmrSnapshot {
        puuid: OTHER.into(),
        json: trim_mmr(&resp).to_string(),
        last_comp_match_id: Some("m-old".into()),
        fetched_ms: 1,
    };
    let now = now_ms();
    h.st.db(move |repo| {
        save_player(
            repo.conn(),
            &PlayerUpdate {
                puuid: OTHER.into(),
                name: Some(("Other".into(), "OTH".into())),
                account_level: 55,
                card_id: "card".into(),
            },
            now,
        )?;
        repo.save_mmr_snapshot(&snapshot)
    })
    .await
    .unwrap();
    assert!(lock(&h.st.live).slots.is_empty());

    let d = crate::details::build(&h.st, OTHER).await.unwrap();
    let card = serde_json::to_value(&d.card).unwrap();
    assert_eq!(card["actWins"], json!(39));
    assert_eq!(card["actGames"], json!(61));
    let rate = card["actWinrate"].as_f64().unwrap();
    assert!((rate - 39.0 / 61.0).abs() < 1e-3, "actWinrate {rate}");
    assert_eq!(card["isSelf"], json!(false));
}

// ---------------------------------------------------------------------
// Task 14 fix round 1: the user's own level survives HideAccountLevel
// ---------------------------------------------------------------------

/// The user's own roster row while `HideAccountLevel` is on (level 87), saved
/// the way `apply_roster` saves it: the level must reach the DB (R100).
async fn save_hidden_self(st: &AppState) {
    let mut me = roster(ME, false);
    me.hide_account_level = true;
    me.account_level = 87;
    let now = now_ms();
    st.db(move |repo| save_player(repo.conn(), &me.player_update(ME), now))
        .await
        .unwrap();
}

#[tokio::test]
async fn own_hidden_level_shows_on_the_closed_card() {
    let h = harness().await;
    save_hidden_self(&h.st).await;
    let db =
        h.st.db(|repo| load_player_db(repo, Some(ME), ME))
            .await
            .unwrap();
    assert_eq!(db.row.as_ref().unwrap().account_level, 87);
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Closed;
        live.slots = vec![crate::state::closed_self_slot(ME, db).unwrap()];
    }
    h.st.publish();
    let card = card_json(&h.st, ME);
    assert_eq!(card["isSelf"], json!(true));
    assert_eq!(
        card["level"],
        json!(87),
        "the Closed stage shows the user's own level"
    );
}

/// R215: with the level hidden, Riot's Agent Select and In Game answers carry
/// the user's own entry as `AccountLevel: 0` (the user's real capture). The
/// self card still shows the level stored from the lobby.
#[tokio::test]
async fn own_hidden_level_zeroed_by_riot_in_game_shows_the_stored_level() {
    let h = harness().await;
    save_hidden_self(&h.st).await;
    let mut slot = slot_for(&h.st, ME, true).await;
    slot.roster.hide_account_level = true;
    slot.roster.account_level = 0;
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Ingame;
        live.slots = vec![slot];
    }
    h.st.publish();
    assert_eq!(card_json(&h.st, ME)["level"], json!(87));
}

#[tokio::test]
async fn own_hidden_level_shows_in_own_off_screen_details() {
    let h = harness().await;
    save_hidden_self(&h.st).await;
    assert!(lock(&h.st.live).slots.is_empty());
    let d = crate::details::build(&h.st, ME).await.unwrap();
    let card = serde_json::to_value(&d.card).unwrap();
    assert_eq!(card["isSelf"], json!(true));
    assert_eq!(card["level"], json!(87));
}

#[tokio::test]
async fn another_players_hidden_level_is_never_stored() {
    let h = harness().await;
    let mut other = roster(OTHER, false);
    other.hide_account_level = true;
    other.account_level = 120;
    let now = now_ms();
    let db =
        h.st.db(move |repo| {
            save_player(repo.conn(), &other.player_update(ME), now)?;
            load_player_db(repo, Some(ME), OTHER)
        })
        .await
        .unwrap();
    assert_eq!(db.row.unwrap().account_level, 0);
}

#[tokio::test]
async fn a_level_another_player_now_hides_is_forgotten_in_their_off_screen_details() {
    // R100: OTHER was seen at Lv 150, then hides their level. Their live
    // card says `Lv —`; once they are off screen, Details must too.
    let h = harness().await;
    let now = now_ms();
    h.st.db(move |repo| {
        save_player(
            repo.conn(),
            &PlayerUpdate {
                puuid: OTHER.into(),
                name: Some(("Other".into(), "OTH".into())),
                account_level: 150,
                card_id: "card".into(),
            },
            now,
        )
    })
    .await
    .unwrap();
    let mut other = roster(OTHER, false);
    other.hide_account_level = true;
    other.account_level = 0;
    let mut poller = crate::poll::Poller::held(h.st.clone());
    poller
        .apply_roster(
            &h.session,
            Stage::Ingame,
            None,
            vec![roster(ME, false), other],
        )
        .await;
    {
        // The match ends: OTHER leaves the screen.
        let mut live = lock(&h.st.live);
        live.slots.clear();
        live.current.players.clear();
    }

    let d = crate::details::build(&h.st, OTHER).await.unwrap();
    let card = serde_json::to_value(&d.card).unwrap();
    assert_eq!(card["level"], Value::Null, "{card}");
}

#[tokio::test]
async fn a_player_known_only_from_stored_matches_has_details_named_from_them() {
    // OTHER was never on a live roster (no `players` row): the user saved
    // them from a History scoreboard. Their Details still opens, with the
    // name the stored matches give and an unknown level.
    let h = harness().await;
    store_earlier_shared_matches(&h.st).await;
    let d = crate::details::build(&h.st, OTHER).await.unwrap();
    let card = serde_json::to_value(&d.card).unwrap();
    assert_eq!(
        card["name"],
        json!({"kind": "visible", "name": "Other", "tag": "OTH"}),
        "{card}"
    );
    assert_eq!(card["level"], Value::Null);
}

#[tokio::test]
async fn an_open_profile_off_the_roster_follows_who_is_hidden_on_it() {
    // R18: OTHER's drawer is open from Saved; MATE, OTHER's Top 3 teammate,
    // then shows incognito on the live roster: the drawer stops naming them
    // from OTHER's history.
    let h = harness().await;
    let start_ms = now_ms() - 3_600_000;
    h.st.db(move |repo| {
        let m = Match {
            match_id: "comp-1".into(),
            map_id: "/Game/Maps/Ascent/Ascent".into(),
            queue_id: "competitive".into(),
            start_ms,
            winning_team: Some("Blue".into()),
            is_ranked: true,
            rounds_played: Some(20),
            game_length_ms: None,
        };
        let players = [
            player_row(OTHER, "Blue", "Other", "OTH"),
            player_row(MATE, "Blue", "Mate", "MAT"),
        ];
        repo.upsert_match(&m, &[], &players)
    })
    .await
    .unwrap();
    let first = crate::commands::player_details_for(&h.st, OTHER)
        .await
        .unwrap();
    let mate = |d: &opd1_core::model::PlayerDetails| {
        serde_json::to_value(d).unwrap()["topTeammates"][0]["name"].clone()
    };
    assert_eq!(mate(&first)["kind"], json!("visible"), "{}", mate(&first));

    let hidden_mate = slot_for(&h.st, MATE, true).await;
    lock(&h.st.live).slots = vec![hidden_mate];
    crate::details::refresh_open_after_live_change(&h.st).await;
    let last = h.rec.details.lock().unwrap().last().cloned().unwrap();
    assert_ne!(mate(&last)["kind"], json!("visible"), "{}", mate(&last));
}

// ---------------------------------------------------------------------
// Task 14: a failed match history never feeds party marks
// ---------------------------------------------------------------------

/// OTHER and MATE played their last two matches together in an earlier
/// session: both are in the DB with the same team, and both histories are
/// indexed. Party detection reads exactly this.
async fn store_earlier_shared_matches(st: &AppState) {
    let matches = [("s1", 5_000), ("s2", 6_000)];
    st.db(move |repo| {
        for (id, start_ms) in matches {
            let m = Match {
                match_id: id.into(),
                map_id: "/Game/Maps/Ascent/Ascent".into(),
                queue_id: "unrated".into(),
                start_ms,
                winning_team: None,
                is_ranked: false,
                rounds_played: None,
                game_length_ms: None,
            };
            let players = [
                player_row(OTHER, "Red", "Other", "OTH"),
                player_row(MATE, "Red", "Mate", "MAT"),
            ];
            repo.upsert_match(&m, &[], &players)?;
            for puuid in [OTHER, MATE] {
                repo.index_history(
                    puuid,
                    &[HistoryEntry {
                        match_id: id.into(),
                        queue_id: "unrated".into(),
                        start_ms,
                    }],
                )?;
            }
        }
        Ok(())
    })
    .await
    .unwrap();
}

fn history_of(puuid: &str) -> Value {
    json!({"Subject": puuid, "History": [
        {"MatchID": "s2", "GameStartTime": 6_000, "QueueID": "unrated"},
        {"MatchID": "s1", "GameStartTime": 5_000, "QueueID": "unrated"}
    ]})
}

/// Syncs ME, OTHER and MATE in an In Game roster where OTHER and MATE
/// shared their last two matches. MATE's history always answers; OTHER's
/// answers only when `other_history_ok` (otherwise it stays the harness's 500).
/// `sabotage_sql` runs once the slots are built and before the worker starts:
/// it breaks a SQLite read or write the sync depends on (`""` = nothing).
async fn run_party_scenario(other_history_ok: bool, sabotage_sql: &str) -> Harness {
    let h = harness().await;
    store_earlier_shared_matches(&h.st).await;
    get(
        &h.server,
        &format!("/match-history/v1/history/{MATE}"),
        history_of(MATE),
    )
    .await;
    if other_history_ok {
        // Beats the harness's 500 for OTHER's history (lower number = first).
        Mock::given(method("GET"))
            .and(path(format!("/match-history/v1/history/{OTHER}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(history_of(OTHER)))
            .with_priority(1)
            .mount(&h.server)
            .await;
    }
    {
        let slots = vec![
            slot_for(&h.st, ME, false).await,
            slot_for(&h.st, OTHER, false).await,
            slot_for(&h.st, MATE, false).await,
        ];
        let mut live = lock(&h.st.live);
        live.stage = Stage::Ingame;
        live.slots = slots;
    }
    let sql = sabotage_sql.to_string();
    h.st.db(move |repo| repo.conn().execute_batch(&sql))
        .await
        .expect("sabotage applies");
    fetch_self_name(&h.st, &h.session).await.unwrap();
    let id = lock(&h.st.live).try_start_worker().expect("work pending");
    run_worker(h.st.clone(), h.session.clone(), id).await;
    h
}

#[tokio::test]
async fn failed_history_never_feeds_party_marks() {
    // OTHER's match history fails (500): the history stored from an earlier
    // session must not link OTHER to MATE, so neither card gets a stripe.
    let h = run_party_scenario(false, "").await;
    {
        let live = lock(&h.st.live);
        assert!(live.synced.contains(OTHER), "the sync itself ran");
        assert!(live.synced.contains(MATE));
        assert!(!live.party_ready.contains(OTHER), "no history, no party");
        assert!(live.party_ready.contains(MATE));
    }
    assert_eq!(card_json(&h.st, OTHER)["party"], Value::Null);
    assert_eq!(card_json(&h.st, MATE)["party"], Value::Null);

    // Control: with the history answering, the same DB links the two.
    let h = run_party_scenario(true, "").await;
    assert!(lock(&h.st.live).party_ready.contains(OTHER));
    let (other, mate) = (
        card_json(&h.st, OTHER)["party"].clone(),
        card_json(&h.st, MATE)["party"].clone(),
    );
    assert!(other.is_object(), "OTHER is in a party: {other}");
    assert_eq!(other["group"], mate["group"], "same party");
}

/// Both stored histories link OTHER and MATE (see `store_earlier_shared_matches`),
/// so any path that lets OTHER into `party_ready` on stale rows paints a stripe.
fn assert_no_party_stripe(h: &Harness) {
    assert!(
        !lock(&h.st.live).party_ready.contains(OTHER),
        "a SQLite failure must not mark OTHER's history as current"
    );
    assert_eq!(card_json(&h.st, OTHER)["party"], Value::Null);
    assert_eq!(card_json(&h.st, MATE)["party"], Value::Null);
}

#[tokio::test]
async fn failed_history_write_never_feeds_party_marks() {
    // OTHER's history answers, but writing it to SQLite fails: what is stored
    // is still the earlier session's, so it must not link OTHER to MATE.
    let h = run_party_scenario(
        true,
        "CREATE TRIGGER no_history_writes BEFORE INSERT ON history_index
         BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .await;
    assert!(
        lock(&h.st.live).synced.contains(OTHER),
        "the sync itself ran"
    );
    assert_no_party_stripe(&h);
}

#[tokio::test]
async fn failed_bundle_reload_never_feeds_party_marks() {
    // The history is written, but the post-sync reload of OTHER's bundle
    // fails (a corrupt comp_updates row makes the read error), so the slot
    // keeps the earlier session's `recent`: no party mark from it.
    let h = run_party_scenario(
        true,
        &format!(
            "INSERT INTO comp_updates
                 (puuid, match_id, season_id, tier_after, rr_after, rr_earned, start_ms)
             VALUES ('{OTHER}', 'bad', 's', 'x', 0, 0, 1);"
        ),
    )
    .await;
    let reload = h.st.db(|repo| load_player_db(repo, Some(ME), OTHER)).await;
    assert!(reload.is_none(), "the sabotage really breaks the reload");
    assert!(
        lock(&h.st.live).synced.contains(OTHER),
        "the sync itself ran"
    );
    assert_no_party_stripe(&h);
}

/// Task 15's Match Details, Player Details and loadout tests (their own
/// file; same harness).
#[cfg(test)]
mod details_loadouts;

/// Task 15b's own-history backfill tests (R101; their own file; same
/// harness).
#[cfg(test)]
pub(crate) mod backfill;

/// R150's names-fill tests (their own file; same harness).
#[cfg(test)]
mod names_fill;

/// R154's and R155's rank tests: the rank without an MMR answer, and the
/// bounded retry of a failed rank sync (their own file; same harness).
#[cfg(test)]
mod rank;

/// R161's live-tier tests: the rank from the roster answers (their own file;
/// same harness).
#[cfg(test)]
mod live_tier;

/// B2's `"mystats"` push tests (their own file; same harness).
#[cfg(test)]
mod my_stats;

/// B1's own competitive-updates backfill tests (their own file; same
/// harness).
#[cfg(test)]
pub(crate) mod comp_backfill;

/// R158's diagnostics tests: the failed-call warn line and `dump_raw` (their
/// own file; same harness).
#[cfg(test)]
mod diagnostics;

/// R162's current-act tests (Riot's content-service; their own file; same
/// harness).
#[cfg(test)]
mod act;

/// Waits until `cond()` holds, looking again every millisecond. The wait ends
/// at the event, not at a count of scheduler turns or a guessed duration, so
/// a slow or loaded machine only makes it longer; 30 s turns a condition that
/// never comes into a failure instead of a hang.
pub(crate) async fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let waited = tokio::time::timeout(Duration::from_secs(30), async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "never happened: {what}");
}

/// R189's status feed, saved-player alert and profile extras tests (their
/// own file; same harness).
#[cfg(test)]
mod status;

/// The live state's account signal (`selfPuuid`): a switch to an account
/// with no self card is still announced (own file; same harness).
#[cfg(test)]
mod account;

/// R216's `Request more information` tests (their own file; same harness).
#[cfg(test)]
mod more_info;

/// R163's keyed close and late-open tests (their own file; same harness).
#[cfg(test)]
mod ui_open;

/// R165's sync-order tests: rank first for the whole roster, the retries of
/// names and partial syncs (their own file; same harness).
#[cfg(test)]
mod sync_order;

/// B7's scale tests: the shell's DB reads on a heavy user's database (their
/// own file; builds its own DB, not the harness).
#[cfg(test)]
mod db_scale;

/// Names on screen across a stage change: a name the DB already stores is
/// not blanked by a reset transition (their own file; same harness).
#[cfg(test)]
mod name_stability;

/// V04's bounded local cohorts: roster/view cycles, same-key coalescing and
/// image cache/large-body limits (their own file; same harness).
#[cfg(test)]
mod resource_soak;

/// Deterministic offline Riot simulation harness covering the full match lifecycle.
#[cfg(test)]
pub(crate) mod simulation;

/// R215: the user's real captured Riot answers (lightly anonymized), replayed
/// through every stage (their own file; same harness).
#[cfg(test)]
mod replay;

/// The live-match simulator: the whole app on the real captures, driven
/// from the UI through an HTTP bridge (docs/simulation.md).
#[cfg(test)]
mod sim;
