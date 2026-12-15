//! Names on screen survive a stage change: the live `names()` answer of a
//! stage is written to the DB, but a roster slot keeps the DB bundle it was
//! installed with. A reset transition (into the Lobby) clears the in-memory
//! answers (`forget_synced`) — the renamed-player refresh — so unless the
//! slot's `players` row is read again the card has no name even though the
//! DB stored it seconds earlier.
//!
//! Six tests, all through the real `Poller`:
//! - the dodge case (Agent Select -> Lobby) — the regression for the fix;
//! - the match-end case (In Game -> Lobby) — the other reset transition the
//!   defect reaches, with the same stale-slot setup;
//! - the failed roster fetch after a reset (`show_self_only`, then the retry):
//!   it shows the DB name on the retry install. This one passes on the
//!   baseline too, and on purpose: `show_self_only` replaces every slot with
//!   the user's card, so the retry installs every other player as a *new*
//!   slot and reads their full DB bundle — the carried stale row this fix
//!   covers cannot survive that path. It is kept as coverage of the retry
//!   transition, not as a reproducer of the defect.
//! - the hidden player's remembered name at a reset (R145): a match row naming
//!   an incognito party member is stored while its slot is carried, so the DB
//!   knows a newer remembered name than the slot's bundle; the reset install
//!   must show it (None -> Some, and older -> newer), never blanks it, and
//!   still never asks name-service for the hidden player;
//! - the remembered-name recency guard: a slot whose remembered name is newer
//!   than a racing reread keeps it;
//! - the cross-player match store: a match stored while a hidden player is
//!   already on screen and synced refreshes their carried card at once, and an
//!   older store (or one naming no carried hidden player) refreshes nothing.
//!
//! Five tests start with the app opening into a live stage (mid Agent Select
//! or mid match), wait until a name is on screen while its rank phase is still
//! in flight (the slot provably holds the older row), then let the stage go
//! back to the Lobby: the player stays on the roster and the DB knows the
//! name, so no published Lobby state may show the name as loading/missing.
//! The cross-player store tests stay in Agent Select: the store (not a stage
//! change) is what must refresh the card there.

use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;

use super::account::{match_row, mplayer, store_played};
use crate::state::BundleProbe;

use opd1_core::model::{DisplayName, Field, LiveState, RememberedSource};
use opd1_core::names::KnownName;
use opd1_core::presence::Stage;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::*;
use crate::poll::Poller;
use crate::state::lock;

/// The name `OTHER`'s card shows once its Riot ID resolved.
fn want_name() -> Option<(String, String)> {
    Some(("Other".to_string(), "OTH".to_string()))
}

/// The switchable presence blob of the user's own VALORANT presence.
type Blob = Arc<Mutex<Option<Value>>>;

fn blob(state: &str, queue: &str) -> Value {
    json!({"sessionLoopState": state, "queueId": queue, "partyId": "party-1",
           "partyClientVersion": "release-11.08-shipping-9-3104338"})
}

async fn presence(h: &Harness, start: Value) -> Blob {
    let cell: Blob = Arc::new(Mutex::new(Some(start)));
    let served = cell.clone();
    Mock::given(method("GET"))
        .and(path("/chat/v4/presences"))
        .respond_with(move |_: &Request| {
            let presences = match served.lock().unwrap().clone() {
                Some(blob) => vec![json!({
                    "puuid": ME, "product": "valorant",
                    "private": BASE64.encode(blob.to_string())
                })],
                None => Vec::new(),
            };
            ResponseTemplate::new(200).set_body_json(json!({ "presences": presences }))
        })
        .with_priority(1)
        .mount(&h.server)
        .await;
    cell
}

fn identity_of(incognito: bool) -> Value {
    json!({"Incognito": incognito, "HideAccountLevel": false,
           "AccountLevel": 10, "PlayerCardID": "card"})
}

fn identity() -> Value {
    identity_of(false)
}

/// The user's party: ME (visible) and `other`, id `party-1`.
async fn mount_party_of(h: &Harness, other: &str, incognito: bool) {
    get(
        &h.server,
        &format!("/parties/v1/players/{ME}"),
        json!({"Subject": ME, "CurrentPartyID": "party-1"}),
    )
    .await;
    get(
        &h.server,
        "/parties/v1/parties/party-1",
        json!({"ID": "party-1", "Members": [
            {"Subject": ME, "PlayerIdentity": identity()},
            {"Subject": other, "PlayerIdentity": identity_of(incognito)}
        ]}),
    )
    .await;
}

/// The user's party: ME and OTHER (both visible), id `party-1`.
async fn mount_party(h: &Harness) {
    mount_party_of(h, OTHER, false).await;
}

/// Agent Select `pg-1` with ME and `other` as the allies.
async fn mount_pregame_of(h: &Harness, other: &str, incognito: bool) {
    get(
        &h.server,
        &format!("/pregame/v1/players/{ME}"),
        json!({"Subject": ME, "MatchID": "pg-1"}),
    )
    .await;
    let ally = json!({"TeamID": "Blue", "Players": [
        {"Subject": ME, "CharacterID": "agent", "CharacterSelectionState": "locked",
         "PlayerIdentity": identity()},
        {"Subject": other, "CharacterID": "agent", "CharacterSelectionState": "locked",
         "PlayerIdentity": identity_of(incognito)}
    ]});
    get(
        &h.server,
        "/pregame/v1/matches/pg-1",
        json!({"MapID": SPLIT_PATH, "AllyTeam": ally, "Teams": [ally]}),
    )
    .await;
}

/// Agent Select `pg-1` with ME and OTHER as the allies.
async fn mount_pregame(h: &Harness) {
    mount_pregame_of(h, OTHER, false).await;
}

/// In Game `cg-1` with ME and OTHER on the same team.
async fn mount_coregame(h: &Harness) {
    get(
        &h.server,
        &format!("/core-game/v1/players/{ME}"),
        json!({"Subject": ME, "MatchID": "cg-1"}),
    )
    .await;
    let player = |puuid: &str| {
        json!({"Subject": puuid, "TeamID": "Blue", "CharacterID": "agent",
               "PlayerIdentity": identity()})
    };
    get(
        &h.server,
        "/core-game/v1/matches/cg-1",
        json!({"MapID": SPLIT_PATH, "Players": [player(ME), player(OTHER)]}),
    )
    .await;
}

/// `puuid`'s rank phase must not finish inside a test: the stage change
/// happens once its name/state is on screen, so its slot still holds the
/// bundle read before the DB learned anything new. A 60 s answer is
/// effectively non-completing (the worker is aborted at the stage change and
/// no test awaits it), which keeps the window open regardless of the machine's
/// load; a short delay could lose the race on a slow runner.
async fn hold_rank_phase(h: &Harness, puuid: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/mmr/v1/players/{puuid}/competitiveupdates")))
        .respond_with(ResponseTemplate::new(500).set_delay(Duration::from_secs(60)))
        .with_priority(1)
        .mount(&h.server)
        .await;
}

/// The name `OTHER`'s card shows in `state`, and whether it is a real name
/// (not the loading / missing wire state).
fn shown_name(state: &LiveState) -> Option<(String, String)> {
    let card = state.players.iter().find(|c| c.puuid == OTHER)?;
    match &card.name {
        Field::Value(DisplayName::Visible { name, tag }) => Some((name.clone(), tag.clone())),
        _ => None,
    }
}

/// Waits for OTHER's name to be published, then asserts the DB stores it and
/// the slot's bundle is still the stale one (read before the name).
async fn wait_for_named_but_stale(h: &Harness) {
    wait_until("OTHER's name on the live card", || {
        shown_name(&h.st.live_state()).is_some()
    })
    .await;
    assert_eq!(shown_name(&h.st.live_state()), want_name());
    // `names_step` writes the row right after it learns the name, and a
    // publish from elsewhere (the loadouts answer, say) can show the name
    // before that write lands on a loaded machine: wait for the row too.
    let stored = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let row =
                h.st.db(|repo| crate::store::load_player(repo.conn(), OTHER))
                    .await
                    .flatten()
                    .and_then(|row| row.name());
            if row.is_some() {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .ok()
    .flatten();
    assert_eq!(stored, want_name(), "the DB stores the resolved name");
    {
        let live = lock(&h.st.live);
        let slot = live.slots.iter().find(|s| s.roster.puuid == OTHER).unwrap();
        assert!(
            slot.db.row.as_ref().and_then(|r| r.name()).is_none(),
            "the slot's DB bundle is stale while the rank phase runs"
        );
    }
}

/// Asserts every published state from `events_before` on that still shows
/// OTHER (stage `menus`) carries the name the DB stores.
fn assert_lobby_never_blanks_other(h: &Harness, events_before: usize) {
    let want = want_name();
    let events = h.live_events();
    let after: Vec<&LiveState> = events[events_before..]
        .iter()
        .filter(|s| s.stage == Stage::Menus)
        .collect();
    assert!(!after.is_empty(), "the Lobby was published");
    for (i, state) in after.iter().enumerate() {
        let shown = state
            .players
            .iter()
            .find(|c| c.puuid == OTHER)
            .map(|c| format!("{:?}", c.name));
        assert_eq!(
            shown_name(state),
            want,
            "state {i} after the reset shows OTHER's name as {shown:?}, but the DB stores it"
        );
    }
}

async fn puts(h: &Harness) -> usize {
    h.server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r: &&Request| {
            r.method.as_str() == "PUT" && r.url.path() == "/name-service/v2/players"
        })
        .count()
}

/// A dodge (Agent Select -> Lobby) played no match: nobody is synced again
/// and no name is asked again (user, 2026-12-15); the stored name stays.
async fn assert_names_not_asked_again(h: &Harness, puts_before: usize) {
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(
        lock(&h.st.live).known_names.contains_key(OTHER),
        "still known"
    );
    assert_eq!(puts(h).await, puts_before, "no new name-service request");
}

/// The rename rule is untouched: a stage reset asks name-service again.
async fn assert_names_asked_again(h: &Harness, puts_before: usize) {
    wait_until("the Lobby asks name-service again after the reset", || {
        lock(&h.st.live).known_names.contains_key(OTHER)
    })
    .await;
    assert!(
        puts(h).await > puts_before,
        "a fresh name-service request goes out after the reset"
    );
}

#[tokio::test]
async fn a_dodge_back_to_the_lobby_keeps_a_name_the_db_already_stores() {
    let h = harness().await;
    hold_rank_phase(&h, OTHER).await;
    mount_party(&h).await;
    mount_pregame(&h).await;
    let cell = presence(&h, blob("PREGAME", "competitive")).await;

    let mut poller = Poller::new(h.st.clone());
    poller.on_connected(h.session.clone()).await;
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Pregame);
    wait_for_named_but_stale(&h).await;

    // A dodge: the Lobby again. OTHER stays on the roster (same party); no
    // match was played, so the sync state and the in-memory names stay.
    let events_before = h.live_events().len();
    let puts_before = puts(&h).await;
    *cell.lock().unwrap() = Some(blob("MENUS", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    assert!(lock(&h.st.live)
        .slots
        .iter()
        .any(|s| s.roster.puuid == OTHER));

    assert_lobby_never_blanks_other(&h, events_before);
    assert_names_not_asked_again(&h, puts_before).await;
    poller.stop_worker();
}

#[tokio::test]
async fn a_match_end_keeps_a_name_the_db_already_stores() {
    // The other reset transition: In Game -> Lobby. The app opened mid-match,
    // so every slot was installed before the live names lookup stored the
    // name; the rank phase is still in flight when the match ends.
    let h = harness().await;
    hold_rank_phase(&h, OTHER).await;
    mount_party(&h).await;
    mount_coregame(&h).await;
    let cell = presence(&h, blob("INGAME", "unrated")).await;

    let mut poller = Poller::new(h.st.clone());
    poller.ingame_loadouts_timeout = Duration::from_millis(50);
    poller.on_connected(h.session.clone()).await;
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Ingame);
    wait_for_named_but_stale(&h).await;

    // The match ends: `match_ended` + the reset transition to the Lobby. The
    // party is still ME + OTHER, so OTHER stays on the roster.
    let events_before = h.live_events().len();
    let puts_before = puts(&h).await;
    *cell.lock().unwrap() = Some(blob("MENUS", "unrated"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    assert!(lock(&h.st.live)
        .slots
        .iter()
        .any(|s| s.roster.puuid == OTHER));

    assert_lobby_never_blanks_other(&h, events_before);
    assert_names_asked_again(&h, puts_before).await;
    poller.stop_worker();
}

#[tokio::test]
async fn a_failed_roster_fetch_after_the_reset_shows_the_stored_name_on_the_retry() {
    // A reset transition whose Lobby roster fetch fails once: `show_self_only`
    // publishes the user's card alone (and drops every other slot), then the
    // retry installs the party again.
    //
    // This test passes on the baseline too, deliberately: because the failed
    // fetch replaced the slots, the retry installs OTHER as a NEW slot and
    // reads its full DB bundle, so the carried stale row cannot reach the
    // screen through this path. It is coverage of the retry transition (the
    // stored name is shown, never a skeleton), not a reproducer of the fixed
    // defect — which needs a carried slot, i.e. a transition whose fetch
    // succeeds (the dodge and match-end tests).
    let h = harness().await;
    hold_rank_phase(&h, OTHER).await;
    mount_party(&h).await;
    mount_pregame(&h).await;
    let cell = presence(&h, blob("PREGAME", "competitive")).await;

    let mut poller = Poller::new(h.st.clone());
    poller.on_connected(h.session.clone()).await;
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Pregame);
    wait_for_named_but_stale(&h).await;

    // The next party fetch (the reset transition's roster fetch) fails once.
    Mock::given(method("GET"))
        .and(path("/parties/v1/parties/party-1"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&h.server)
        .await;

    let events_before = h.live_events().len();
    let puts_before = puts(&h).await;
    *cell.lock().unwrap() = Some(blob("MENUS", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus, "still the Lobby");
    {
        let state = h.st.live_state();
        assert_eq!(
            state.players.len(),
            1,
            "the failed fetch shows the user only"
        );
        assert!(state.players[0].is_self);
        assert_eq!(
            shown_name(&state),
            None,
            "OTHER is not on the failed roster"
        );
    }
    // Nothing published in that window may have shown OTHER without a name
    // (it was not shown at all).
    for state in &h.live_events()[events_before..] {
        if state.players.iter().any(|c| c.puuid == OTHER) {
            assert_eq!(
                shown_name(state),
                want_name(),
                "a state that shows OTHER must carry the stored name"
            );
        }
    }

    // The retry has the fetch's own path (`fetch_or_retry` -> `fetch_roster` ->
    // `fetch_party`); called directly instead of waiting out the 2 s retry
    // timer, so the test needs no wall-clock wait.
    poller.fetch_party(&h.session, ME).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    assert_eq!(
        shown_name(&h.st.live_state()),
        want_name(),
        "the retry install shows the name the DB stores"
    );
    assert_names_not_asked_again(&h, puts_before).await;
    poller.stop_worker();
}

/// Asserts every Lobby state published from `events_before` on that still
/// shows HIDDEN carries the remembered name the DB holds.
fn assert_lobby_shows_remembered_for_hidden(h: &Harness, events_before: usize, want: &DisplayName) {
    let events = h.live_events();
    let after: Vec<&LiveState> = events[events_before..]
        .iter()
        .filter(|s| s.stage == Stage::Menus)
        .collect();
    assert!(!after.is_empty(), "the Lobby was published");
    for (i, state) in after.iter().enumerate() {
        let Some(card) = state.players.iter().find(|c| c.puuid == HIDDEN) else {
            continue;
        };
        match &card.name {
            Field::Value(shown) if shown == want => {}
            other => panic!(
                "state {i} after the reset shows HIDDEN's card name as {other:?}, but the DB knows {want:?}"
            ),
        }
    }
}

/// Stores a match ME and HIDDEN played at `start_ms`, with HIDDEN's Riot ID
/// (`Repo::upsert_match`, the same write `sync::store_details` does).
async fn store_match_naming_hidden(
    st: &AppState,
    match_id: &str,
    start_ms: i64,
    name: &str,
    tag: &str,
) {
    let m = Match {
        match_id: match_id.into(),
        map_id: SPLIT_PATH.into(),
        queue_id: "unrated".into(),
        start_ms,
        winning_team: None,
        is_ranked: false,
        rounds_played: None,
        game_length_ms: None,
    };
    let players = vec![
        player_row(ME, "Blue", "Me", "TAG"),
        player_row(HIDDEN, "Blue", name, tag),
    ];
    st.db(move |repo| repo.upsert_match(&m, &[], &players))
        .await
        .unwrap();
}

/// After the overwrite-branch reset, wait for the publishes the tick triggered
/// to settle, then assert the **last** Lobby state that shows HIDDEN carries
/// the DB's newer remembered name, and that no Lobby state after
/// `events_before` blanked the remembered name back to the hidden style.
///
/// A stale state can be published incidentally while a stage change aborts the
/// previous worker: that publish builds from the live model while it still
/// shows the stage and bundle being replaced. It was observed once on a loaded
/// CI runner (the Rust suite took ~62 s instead of ~13 s); the next publish
/// corrects it, so only the last state is a verdict. The first-reset
/// assertions stay strict: every Lobby state there can only be published after
/// the reload.
async fn assert_last_lobby_remembered(h: &Harness, events_before: usize, want: &DisplayName) {
    // Quiescence: stop once no new live event has arrived for a short bounded
    // moment. The worker itself can be blocked on a held rank phase by design,
    // so there is no "worker drained" signal to wait for.
    let mut seen = h.live_events().len();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(40)).await;
        let now = h.live_events().len();
        if now == seen {
            break;
        }
        seen = now;
    }
    let events = h.live_events();
    let after: Vec<&LiveState> = events[events_before..]
        .iter()
        .filter(|s| s.stage == Stage::Menus)
        .collect();
    // (b) The remembered name may never be blanked back to the hidden style.
    for (i, state) in after.iter().enumerate() {
        let Some(card) = state.players.iter().find(|c| c.puuid == HIDDEN) else {
            continue;
        };
        assert!(
            matches!(card.name, Field::Value(DisplayName::Remembered { .. })),
            "state {i} after the reset blanked HIDDEN's remembered name: {:?}",
            card.name
        );
    }
    // (a) The last Lobby state that shows HIDDEN is the verdict.
    let Some(last) = after
        .iter()
        .rev()
        .find(|s| s.players.iter().any(|c| c.puuid == HIDDEN))
    else {
        panic!("no Lobby state after the reset shows HIDDEN");
    };
    let shown = last
        .players
        .iter()
        .find(|c| c.puuid == HIDDEN)
        .map(|c| c.name.clone())
        .unwrap();
    assert_eq!(
        shown,
        Field::Value(want.clone()),
        "the last Lobby state must carry the DB's newer remembered name"
    );
}

#[tokio::test]
async fn a_hidden_player_carried_through_a_reset_shows_the_remembered_name_the_db_now_knows() {
    // R145: a hidden player's card shows `slot.db.remembered`, refreshed at a
    // roster install, by that player's own sync publish, or by a names fill
    // (`reload_slots`). A match row naming them can be stored in between
    // (another roster player's matches phase, the post-match store, the
    // backfill: all `Repo::upsert_match` through `sync::store_details`), and
    // the reset install only re-read the `players` row, so the newer
    // remembered data would not reach the card: it kept `HiddenPlayer`
    // although the DB knew a name.
    let h = harness().await;
    // HIDDEN is the user's party member and stays incognito; its rank phase is
    // held, so nothing reloads its bundle after the roster install.
    hold_rank_phase(&h, HIDDEN).await;
    mount_party_of(&h, HIDDEN, true).await;
    mount_pregame_of(&h, HIDDEN, true).await;
    let cell = presence(&h, blob("PREGAME", "competitive")).await;

    let mut poller = Poller::new(h.st.clone());
    poller.on_connected(h.session.clone()).await;
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Pregame);

    // The installed bundle knows no name yet: the card is in the hidden style.
    {
        let live = lock(&h.st.live);
        let slot = live
            .slots
            .iter()
            .find(|s| s.roster.puuid == HIDDEN)
            .unwrap();
        assert!(
            slot.db.remembered.is_none(),
            "nothing known at the bundle read"
        );
    }
    let hidden_style =
        h.st.live_state()
            .players
            .iter()
            .find(|c| c.puuid == HIDDEN)
            .map(|c| c.name.clone())
            .unwrap();
    assert!(
        matches!(
            hidden_style,
            Field::Value(DisplayName::HiddenAgent { .. }) | Field::Value(DisplayName::HiddenPlayer)
        ),
        "the card is in the hidden style, not a name: {hidden_style:?}"
    );

    // The DB learns the name while the slot is carried. `store_split_match`
    // writes a match ME and HIDDEN played (`Repo::upsert_match`, the same
    // write `sync::store_details` does), so `known_name` is `OwnMatch`.
    let start = store_split_match(&h.st).await;
    let known =
        h.st.db(|repo| repo.known_name(ME, HIDDEN))
            .await
            .flatten()
            .expect("the DB knows HIDDEN now");
    assert_eq!(
        (known.name.as_str(), known.tag.as_str(), known.source),
        ("SecretName", "HID", RememberedSource::OwnMatch)
    );
    {
        let live = lock(&h.st.live);
        let slot = live
            .slots
            .iter()
            .find(|s| s.roster.puuid == HIDDEN)
            .unwrap();
        assert!(
            slot.db.remembered.is_none(),
            "the carried slot still has the bundle read before the store"
        );
    }
    let want = DisplayName::Remembered {
        name: "SecretName".into(),
        tag: "HID".into(),
        source: RememberedSource::OwnMatch,
        from_map_id: None, // the asset tables are not loaded here
        from_start_ms: Some(start),
    };

    // A dodge: the Lobby. HIDDEN stays in the party; the rows are reread.
    let events_before = h.live_events().len();
    *cell.lock().unwrap() = Some(blob("MENUS", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    assert!(lock(&h.st.live)
        .slots
        .iter()
        .any(|s| s.roster.puuid == HIDDEN));
    assert_lobby_shows_remembered_for_hidden(&h, events_before, &want);

    // A second reset transition (Lobby -> Agent Select, no reset -> Lobby,
    // reset) keeps it as well.
    let events_before = h.live_events().len();
    *cell.lock().unwrap() = Some(blob("PREGAME", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Pregame);
    *cell.lock().unwrap() = Some(blob("MENUS", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    assert_lobby_shows_remembered_for_hidden(&h, events_before, &want);

    // Overwrite branch: the slot now shows the older remembered name, and a
    // newer match naming HIDDEN is stored. The next reset must upgrade the
    // card to the newer name, source kind and start time.
    let newer_start = start + 60_000;
    store_match_naming_hidden(&h.st, "m-newer", newer_start, "NewerName", "NEW").await;
    let newer_known =
        h.st.db(|repo| repo.known_name(ME, HIDDEN))
            .await
            .flatten()
            .expect("the DB knows the newer name now");
    assert_eq!(
        (
            newer_known.name.as_str(),
            newer_known.tag.as_str(),
            newer_known.start_ms
        ),
        ("NewerName", "NEW", Some(newer_start))
    );
    {
        let live = lock(&h.st.live);
        let slot = live
            .slots
            .iter()
            .find(|s| s.roster.puuid == HIDDEN)
            .unwrap();
        assert_eq!(
            slot.db.remembered.as_ref().map(|k| k.name.as_str()),
            Some("SecretName"),
            "the slot still shows the older remembered name"
        );
    }
    let events_before = h.live_events().len();
    // Stop the Lobby's worker before the stage toggles. An in-flight publish
    // from it (the worker the previous install started) can otherwise land
    // between the toggles' awaits and be counted as a "post-reset" state; that
    // incidental state is not this test's defect and the installs restart the
    // worker. The assertion below is load-robust regardless (last state).
    poller.stop_worker();
    *cell.lock().unwrap() = Some(blob("PREGAME", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Pregame);
    *cell.lock().unwrap() = Some(blob("MENUS", "competitive"));
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    let want_newer = DisplayName::Remembered {
        name: "NewerName".into(),
        tag: "NEW".into(),
        source: RememberedSource::OwnMatch,
        from_map_id: None,
        from_start_ms: Some(newer_start),
    };
    assert_last_lobby_remembered(&h, events_before, &want_newer).await;

    // Privacy: a live-incognito player's name is never requested.
    for r in h.server.received_requests().await.unwrap() {
        if r.method.as_str() == "PUT" && r.url.path() == "/name-service/v2/players" {
            let body = String::from_utf8_lossy(&r.body);
            assert!(
                !body.contains(HIDDEN),
                "a hidden player was sent to name-service: {body}"
            );
        }
    }
    poller.stop_worker();
}

#[tokio::test]
async fn a_remembered_name_newer_than_the_reread_is_not_downgraded_by_a_reset() {
    // The DB only ever grows, so a plain DB read cannot be older than what a
    // slot already shows. The reset reread can still race an on-demand
    // `reload_slot`/`reload_slots` (a fill or an open Details) that installs a
    // newer bundle after the read. This pins the guard's comparison by
    // constructing the post-race state directly — the slot carries a newer
    // remembered name than the DB read will return — and holds HIDDEN's rank
    // phase so no sync publish replaces the slot's bundle afterwards.
    let h = harness().await;
    hold_rank_phase(&h, HIDDEN).await;
    mount_party_of(&h, HIDDEN, true).await;
    // The DB's remembered name: the stored match naming HIDDEN, at `start`.
    let start = store_split_match(&h.st).await;
    presence(&h, blob("MENUS", "competitive")).await;
    let mut poller = Poller::new(h.st.clone());
    poller.on_connected(h.session.clone()).await;

    // The live model while Agent Select shows HIDDEN, with a newer remembered
    // name already installed in its slot (as a racing reload would leave it).
    let newer = KnownName {
        name: "NewerName".into(),
        tag: "NEW".into(),
        map_id: None,
        start_ms: Some(start + 60_000),
        source: RememberedSource::Seen,
    };
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Pregame;
        live.in_match = true;
        live.slots = vec![
            Slot {
                roster: roster(ME, false),
                db: PlayerDb::default(),
            },
            Slot {
                roster: roster(HIDDEN, true),
                db: PlayerDb {
                    remembered: Some(newer),
                    ..Default::default()
                },
            },
        ];
    }
    poller.stage = Stage::Pregame;

    // The dodge: the reset transition rereads the DB (older) and must keep the
    // slot's newer remembered name.
    let events_before = h.live_events().len();
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Menus);
    let want = DisplayName::Remembered {
        name: "NewerName".into(),
        tag: "NEW".into(),
        source: RememberedSource::Seen,
        from_map_id: None,
        from_start_ms: Some(start + 60_000),
    };
    assert_lobby_shows_remembered_for_hidden(&h, events_before, &want);
    poller.stop_worker();
}

/// A match `match_id` the user and `puuid` played, where match-details carries
/// `name#tag` for them (post-match answers can show it, R142/R143/R145).
fn match_body(match_id: &str, start_ms: i64, puuid: &str, name: &str, tag: &str) -> Value {
    json!({
        "matchInfo": {
            "matchId": match_id, "mapId": SPLIT_PATH,
            "gameStartMillis": start_ms, "queueId": "unrated",
            "isRanked": false, "completionState": "Completed"
        },
        "players": [
            {"subject": ME, "gameName": "Me", "tagLine": "TAG", "teamId": "Blue",
             "partyId": "p", "characterId": "agent",
             "stats": {"score": 1, "roundsPlayed": 20, "kills": 20, "deaths": 10, "assists": 3}},
            {"subject": puuid, "gameName": name, "tagLine": tag, "teamId": "Blue",
             "partyId": "p", "characterId": "agent",
             "stats": {"score": 1, "roundsPlayed": 20, "kills": 5, "deaths": 15, "assists": 1}}
        ],
        "teams": [
            {"teamId": "Blue", "won": true, "roundsWon": 13},
            {"teamId": "Red", "won": false, "roundsWon": 7}
        ],
        "roundResults": []
    })
}

/// Mounts `match_id` with those names and stores it through the real
/// `sync::store_details` (the path the worker, the backfill and Match Details
/// all use).
async fn store_late_match(h: &Harness, body: Value, match_id: &str) {
    get(
        &h.server,
        &format!("/match-details/v1/matches/{match_id}"),
        body,
    )
    .await;
    let details = h.session.match_details(match_id).await.unwrap();
    crate::sync::store_details(&h.st, details, |_, _, _| {}).await;
}

#[tokio::test]
async fn a_match_stored_while_a_hidden_player_is_carried_refreshes_their_remembered_name() {
    // R145 ordering gap: the worker syncs roster players in display order
    // (`order_players`), so a hidden party member's own publish can already be
    // done when a later player's matches phase stores a match that names them
    // (e.g. the party is synced before the enemies, and an enemy's old match
    // names the hidden ally). No slot refresh used to follow that store, so
    // the card kept its older name/`HiddenPlayer` until the next reset, fill
    // or own sync. This stores the match through the real `sync::store_details`
    // path while the hidden player is on screen and already synced.
    let h = harness().await;
    mount_party_of(&h, HIDDEN, true).await;
    mount_pregame_of(&h, HIDDEN, true).await;
    presence(&h, blob("PREGAME", "competitive")).await;
    let mut poller = Poller::new(h.st.clone());
    poller.on_connected(h.session.clone()).await;
    poller.presence_tick(&h.session).await.unwrap();
    assert_eq!(h.st.live_state().stage, Stage::Pregame);
    // HIDDEN's own sync pass is done: its rank and matches phases published
    // its bundle, so nothing else will refresh it for this stage.
    wait_until("HIDDEN synced", || lock(&h.st.live).synced.contains(HIDDEN)).await;
    let before =
        h.st.live_state()
            .players
            .iter()
            .find(|c| c.puuid == HIDDEN)
            .map(|c| c.name.clone())
            .unwrap();
    // The DB's best known name before the store is the harness match's
    // (SecretName#HID, from ME's matches phase), and the card shows it.
    let pre =
        h.st.db(|repo| repo.known_name(ME, HIDDEN))
            .await
            .flatten()
            .expect("the earlier harness store named HIDDEN");
    assert_eq!((pre.name.as_str(), pre.tag.as_str()), ("SecretName", "HID"));

    // A newer match naming HIDDEN is stored while the hidden card is carried,
    // through the same `store_details` the worker and Match Details use.
    let start_ms = now_ms() - 60_000;
    store_late_match(
        &h,
        match_body("m-late", start_ms, HIDDEN, "LateName", "LATE"),
        "m-late",
    )
    .await;

    // The store refreshes the carried hidden slot from the DB: the card shows
    // the newer name/source/start at once (no wait for the next publish).
    let want = Field::Value(DisplayName::Remembered {
        name: "LateName".into(),
        tag: "LATE".into(),
        source: RememberedSource::OwnMatch,
        from_map_id: None, // the asset tables are not loaded here
        from_start_ms: Some(start_ms),
    });
    let after =
        h.st.live_state()
            .players
            .iter()
            .find(|c| c.puuid == HIDDEN)
            .map(|c| c.name.clone())
            .unwrap();
    assert_eq!(
        after, want,
        "the stored match's name reaches the carried hidden card at once (before: {before:?})"
    );

    // Privacy guard (not the reproducer): the refresh/store paths above must
    // never request a live-incognito player's name from name-service.
    for r in h.server.received_requests().await.unwrap() {
        if r.method.as_str() == "PUT" && r.url.path() == "/name-service/v2/players" {
            let body = String::from_utf8_lossy(&r.body);
            assert!(
                !body.contains(HIDDEN),
                "a hidden player was sent to name-service: {body}"
            );
        }
    }
    poller.stop_worker();
}

#[tokio::test]
async fn an_older_stored_match_does_not_refresh_a_newer_remembered_name() {
    // Perf/recency guard on the store refresh: an own-history backfill can
    // store hundreds of old matches, so only a match that could be a newer
    // source relaxes a carried hidden slot's bundle (`start_ms` >= the slot's
    // remembered name's; a tie reloads). This also covers the case where the
    // slot already shows a NEWER remembered name than the DB's static read
    // (only a racing reload can leave that): an older store must not trigger a
    // reload that would downgrade it.
    let h = harness().await;
    // The DB knows SecretName#HID from the stored match at `start`.
    let start = store_split_match(&h.st).await;
    // The carried hidden slot already shows a newer remembered name.
    let newer = KnownName {
        name: "NewerName".into(),
        tag: "NEW".into(),
        map_id: None,
        start_ms: Some(start + 60_000),
        source: RememberedSource::Seen,
    };
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Pregame;
        live.in_match = true;
        live.slots = vec![Slot {
            roster: roster(HIDDEN, true),
            db: PlayerDb {
                remembered: Some(newer.clone()),
                ..Default::default()
            },
        }];
    }
    h.st.publish();
    let name_of = |h: &Harness| {
        h.st.live_state()
            .players
            .iter()
            .find(|c| c.puuid == HIDDEN)
            .map(|c| c.name.clone())
            .unwrap()
    };
    let want = Field::Value(DisplayName::Remembered {
        name: "NewerName".into(),
        tag: "NEW".into(),
        source: RememberedSource::Seen,
        from_map_id: None,
        from_start_ms: Some(start + 60_000),
    });
    assert_eq!(name_of(&h), want);
    let events = h.live_events().len();

    // An OLDER match naming HIDDEN is stored (backfill/Match Details): it
    // cannot improve the shown name, so nothing may be reloaded or published.
    store_late_match(
        &h,
        match_body("m-older", start - 60_000, HIDDEN, "OldName", "OLD"),
        "m-older",
    )
    .await;
    assert_eq!(
        name_of(&h),
        want,
        "an older store must not downgrade the slot's newer remembered name"
    );
    assert_eq!(
        h.live_events().len(),
        events,
        "an older store publishes nothing"
    );
}

#[tokio::test]
async fn a_stored_match_naming_a_visible_player_publishes_nothing() {
    // Negative coverage: the store refresh only concerns carried incognito
    // players. A match naming a visible on-screen player must leave the live
    // state byte-identical (no reload, no publish).
    let h = harness().await;
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Pregame;
        live.in_match = true;
        live.slots = vec![Slot {
            roster: roster(OTHER, false),
            db: PlayerDb::default(),
        }];
    }
    h.st.publish();
    let bytes = serde_json::to_vec(&h.st.live_state()).unwrap();
    let events = h.live_events().len();

    store_late_match(
        &h,
        match_body("m-visible", now_ms(), OTHER, "Other", "OTH"),
        "m-visible",
    )
    .await;

    assert_eq!(
        serde_json::to_vec(&h.st.live_state()).unwrap(),
        bytes,
        "a visible-only store changes no live state"
    );
    assert_eq!(
        h.live_events().len(),
        events,
        "a visible-only store publishes nothing"
    );
}

/// R199 (F01): two bundle reads for the same account must install in read
/// order. The first read is parked after its DB result; the second one is
/// requested while the DB already holds a newer name. Without the gate the
/// second installs first, then the parked older one overwrites it and the
/// last live event regresses. A bare owner-string check cannot help: both
/// reads belong to the same owner.
#[tokio::test]
async fn bundle_reads_cannot_install_in_reverse_order() {
    let h = harness().await;
    let old_start = now_ms() - 7_200_000;
    store_played(
        &h.st,
        &match_row("nm-old", old_start),
        &[
            mplayer(ME, "Blue", "Me", "TAG"),
            mplayer(OTHER, "Red", "OldName", "OLD"),
        ],
        ME,
    )
    .await;
    let old_db =
        h.st.db(|repo| load_player_db(repo, Some(ME), OTHER))
            .await
            .expect("the old bundle");
    {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Pregame;
        live.slots = vec![Slot {
            roster: roster(OTHER, true),
            db: old_db,
        }];
    }
    h.st.publish();

    let probe = BundleProbe::new();
    h.st.set_bundle_probe(probe.clone());
    let st = h.st.clone();
    let first = tokio::spawn(async move { st.reload_slot(OTHER).await });
    tokio::time::timeout(Duration::from_secs(5), probe.reached.notified())
        .await
        .expect("the first read reached its post-read barrier");

    let new_start = now_ms() - 3_600_000;
    store_played(
        &h.st,
        &match_row("nm-new", new_start),
        &[
            mplayer(ME, "Blue", "Me", "TAG"),
            mplayer(OTHER, "Red", "NewName", "NEW"),
        ],
        ME,
    )
    .await;

    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let st2 = h.st.clone();
    let second = tokio::spawn(async move {
        st2.reload_slot(OTHER).await;
        let _ = done_tx.send(());
    });
    // With the gate, the second read cannot finish while the first holds it.
    // Without the gate it finishes now, so the test can release the parked
    // older read afterwards and observe the regression.
    let second_waited = tokio::time::timeout(Duration::from_secs(2), done_rx)
        .await
        .is_err();

    probe.release.notify_one();
    first.await.expect("the first reload task");
    second.await.expect("the second reload task");

    {
        let live = lock(&h.st.live);
        let slot = live
            .slots
            .iter()
            .find(|s| s.roster.puuid == OTHER)
            .expect("OTHER still on screen");
        let remembered = slot.db.remembered.as_ref().expect("a remembered name");
        assert_eq!(
            remembered.name, "NewName",
            "the parked older read overwrote the newer bundle"
        );
    }
    let last = h.live_events().last().expect("the newer event").clone();
    let card = last
        .players
        .iter()
        .find(|p| p.puuid == OTHER)
        .expect("OTHER in the last event");
    match &card.name {
        Field::Value(DisplayName::Remembered { name, .. }) => {
            assert_eq!(name, "NewName", "the last live event regressed")
        }
        other => panic!("expected the remembered name, got {other:?}"),
    }
    assert!(
        second_waited,
        "the second read passed the first read's gate"
    );
    assert!(h.st.bundle_reload_is_free(), "the gate must be released");
}
