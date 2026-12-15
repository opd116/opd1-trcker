//! R216's pipeline tests: a profile opened from Live asks Riot nothing until
//! its `Request more information`, which runs the Player Details sync once
//! however often it is pressed, says so through `"moreInfo"` events, and
//! backs off after a failure. A child of `pipeline_tests`.

use opd1_core::model::ProfileScope;
use opd1_core::wire::MoreInfoState;

use super::*;

fn comp_of(puuid: &str) -> String {
    format!("/mmr/v1/players/{puuid}/competitiveupdates")
}

/// OTHER's competitive updates answer (an empty list), ahead of the
/// harness's 500.
async fn comp_answers(h: &Harness, puuid: &str) {
    Mock::given(method("GET"))
        .and(path(comp_of(puuid)))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "Subject": puuid, "Matches": []
        })))
        .with_priority(1)
        .mount(&h.server)
        .await;
}

/// `puuid` waits in the names fill (asked between matches, R150).
fn name_queued(h: &Harness, puuid: &str) -> bool {
    lock(&h.st.live).name_fill.iter().any(|a| a.puuid == puuid)
}

fn state_of(h: &Harness, puuid: &str) -> Option<MoreInfoState> {
    h.st.more_info_snapshot().get(puuid).map(|e| e.state)
}

/// The states `puuid` went through, one per event that changed it.
fn states_seen(h: &Harness, puuid: &str) -> Vec<Option<MoreInfoState>> {
    let mut seen: Vec<Option<MoreInfoState>> = Vec::new();
    for map in h.more_info_events() {
        let now = map.get(puuid).map(|e| e.state);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    seen
}

#[tokio::test]
async fn an_open_from_live_asks_riot_nothing_until_the_request_which_runs_once() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;

    crate::commands::player_details_with(&h.st, OTHER, false)
        .await
        .unwrap();
    // A sync would have started by now (it is spawned before the answer).
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 0);
    assert_eq!(state_of(&h, OTHER), None, "nothing asked yet");
    assert!(
        !name_queued(&h, OTHER),
        "no name ask either until the request"
    );

    // Pressed three times: one sync.
    for _ in 0..3 {
        crate::more_info::request(&h.st, OTHER);
    }
    wait_until("the request is done", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Done)
    })
    .await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 1);
    assert_eq!(
        states_seen(&h, OTHER),
        [
            Some(MoreInfoState::Queued),
            Some(MoreInfoState::Loading),
            Some(MoreInfoState::Done)
        ]
    );
    // Done stays done: reopening and pressing again asks nothing.
    crate::commands::player_details_with(&h.st, OTHER, false)
        .await
        .unwrap();
    crate::more_info::request(&h.st, OTHER);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 1);
}

#[tokio::test]
async fn an_open_from_anywhere_else_syncs_by_itself_and_the_users_own_page_never() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;

    // R222: the user's own page asks Riot nothing on open (its matches come
    // from the live sync and the backfill), from Live or from anywhere.
    for from_live in [false, true] {
        let d = crate::commands::player_details_with(&h.st, ME, !from_live)
            .await
            .unwrap();
        assert_eq!(d.scope, ProfileScope::Act20, "the own page shows the act");
    }
    // Another player's, from History or Saved.
    let d = crate::commands::player_details_with(&h.st, OTHER, true)
        .await
        .unwrap();
    assert_eq!(d.scope, ProfileScope::Act20);
    let comp = comp_of(OTHER);
    let mut asked = 0;
    for _ in 0..1_500 {
        asked = count(&h.server, "GET", &comp).await;
        if asked > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(asked > 0, "OTHER's page synced by itself");
    assert_eq!(
        count(&h.server, "GET", &comp_of(ME)).await,
        0,
        "own page: no sync"
    );
    assert!(
        name_queued(&h, OTHER),
        "its missing name is asked as before"
    );
    assert!(h.st.more_info_snapshot().is_empty(), "no request involved");
}

#[tokio::test]
async fn a_party_member_s_page_stays_on_their_last_five_and_asks_nothing() {
    // R222: the user's own party: last 5 only, no lock, no last-20 sync,
    // from Live or from anywhere else. Their K/D and HS% are shown, over
    // the same 5 matches as their Live row.
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;
    let now = now_ms();
    for i in 0..7 {
        super::status::store_comp_match(
            &h,
            &format!("pm-{i}"),
            SPLIT_PATH,
            now - 10_000 + i,
            &[OTHER],
        )
        .await;
    }
    {
        let mut live = lock(&h.st.live);
        let mut r = roster(OTHER, false);
        r.is_self_party = true;
        live.slots = vec![Slot {
            roster: r,
            db: PlayerDb::default(),
        }];
    }
    for from_live in [true, false] {
        let d = crate::commands::player_details_with(&h.st, OTHER, !from_live)
            .await
            .unwrap();
        assert_eq!(d.scope, ProfileScope::Last5);
        assert_eq!(d.hero_matches, 5, "the last 5");
        assert!(d.hero_kd.is_some() && d.hero_hs.is_some(), "shown, no lock");
        assert_eq!(d.recent.len(), 5);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 0);
}

#[tokio::test]
async fn a_failed_request_backs_off_and_its_claim_is_given_back() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    // OTHER's competitive updates answer 500 (the harness's default).
    let before = now_ms();
    crate::more_info::request(&h.st, OTHER);
    wait_until("the request failed", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Failed)
    })
    .await;
    let retry_at = h.st.more_info_snapshot()[OTHER].retry_at_ms.unwrap();
    let wait = crate::more_info::BACKOFF_FIRST.as_millis() as i64;
    assert!(
        retry_at >= before + wait && retry_at <= now_ms() + wait,
        "{retry_at}"
    );
    let asked = count(&h.server, "GET", &comp_of(OTHER)).await;
    assert!(asked >= 1);

    // Pressed again inside the backoff: nothing is asked.
    crate::more_info::request(&h.st, OTHER);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, asked);
    assert_eq!(state_of(&h, OTHER), Some(MoreInfoState::Failed));
    // The failed sync gave its 120 s claim back (the next open may sync).
    assert!(h.st.claim_details_sync(OTHER));
}

#[tokio::test]
async fn a_failed_open_sync_waits_before_the_next_open_tries_again() {
    // Approved 2026-12-15: a profile opened from History or Saved whose sync
    // failed is not synced again on every reopen; it waits out the same
    // backoff as the request button (15 s, doubling).
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    // OTHER's competitive updates answer 500 (the harness's default).
    crate::commands::player_details_with(&h.st, OTHER, true)
        .await
        .unwrap();
    wait_until("the sync failed", || h.st.details_sync_backing_off(OTHER)).await;
    let asked = count(&h.server, "GET", &comp_of(OTHER)).await;
    assert!(asked >= 1);
    for _ in 0..3 {
        crate::commands::player_details_with(&h.st, OTHER, true)
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        count(&h.server, "GET", &comp_of(OTHER)).await,
        asked,
        "no retry inside the backoff"
    );
    // The request button is not blocked by it (its own backoff applies).
    assert!(h.st.claim_details_sync(OTHER));
}

#[tokio::test]
async fn requests_run_one_at_a_time_in_the_order_pressed() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    for p in [OTHER, MATE] {
        comp_answers(&h, p).await;
    }
    crate::more_info::request(&h.st, OTHER);
    crate::more_info::request(&h.st, MATE);
    wait_until("both are done", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Done)
            && state_of(&h, MATE) == Some(MoreInfoState::Done)
    })
    .await;
    // Never two loading at once, and MATE waited queued while OTHER loaded.
    for map in h.more_info_events() {
        let loading = map
            .values()
            .filter(|e| e.state == MoreInfoState::Loading)
            .count();
        assert!(loading <= 1, "{map:?}");
    }
    assert_eq!(
        states_seen(&h, MATE),
        [
            None,
            Some(MoreInfoState::Queued),
            Some(MoreInfoState::Loading),
            Some(MoreInfoState::Done)
        ]
    );
}

#[tokio::test]
async fn a_reset_clears_the_states_and_tells_the_ui() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;
    crate::more_info::request(&h.st, OTHER);
    wait_until("done", || state_of(&h, OTHER) == Some(MoreInfoState::Done)).await;
    h.st.reset_more_info();
    assert!(h.st.more_info_snapshot().is_empty());
    assert_eq!(h.more_info_events().last(), Some(&Default::default()));
    // Asked again after the reset: inside the 120 s of its last sync, so
    // what is stored is fresh and nothing new is asked.
    crate::more_info::request(&h.st, OTHER);
    wait_until("done again", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Done)
    })
    .await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 1);
}

#[tokio::test]
async fn a_request_waits_for_a_running_sync_and_runs_its_own_when_that_one_fails() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;
    // Another open's sync (History, Saved) holds the claim and still runs.
    assert!(h.st.claim_details_sync(OTHER));
    crate::more_info::request(&h.st, OTHER);
    wait_until("loading", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Loading)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        state_of(&h, OTHER),
        Some(MoreInfoState::Loading),
        "not done while the other sync runs"
    );
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 0);
    // That sync fails and gives its claim back: the request runs its own.
    h.st.release_details_sync(OTHER);
    wait_until("done", || state_of(&h, OTHER) == Some(MoreInfoState::Done)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 1);
}

#[tokio::test]
async fn a_request_that_waited_for_a_sync_which_got_the_data_asks_nothing() {
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;
    assert!(h.st.claim_details_sync(OTHER));
    crate::more_info::request(&h.st, OTHER);
    wait_until("loading", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Loading)
    })
    .await;
    h.st.finish_details_sync(OTHER);
    wait_until("done", || state_of(&h, OTHER) == Some(MoreInfoState::Done)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 0);
}

#[tokio::test]
async fn a_request_that_ends_after_the_drawer_closed_still_asks_the_names_it_uncovered() {
    // Review M5: the request's sync stores the player's matches; the names
    // the page would now lack are asked whether or not the drawer is still
    // open (a Live reopen afterwards is `Done`, syncs nothing and queues
    // nothing).
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;
    crate::commands::player_details_with(&h.st, OTHER, false)
        .await
        .unwrap();
    h.st.close_details(Some(OTHER));
    assert!(h.st.open_details_of(OTHER).is_none(), "closed");

    crate::more_info::request(&h.st, OTHER);
    wait_until("the request is done", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Done)
    })
    .await;
    assert!(name_queued(&h, OTHER), "the unnamed hero is asked");
}

#[tokio::test]
async fn a_request_whose_rank_refresh_fails_ends_failed_not_done() {
    // Review L3: the competitive updates show a newer match, so the rank is
    // refreshed; Riot answers that call with 500 (the harness's default for
    // OTHER). The button must come back (`Try again` after the backoff), not
    // vanish with an old rank.
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    let mut rows = comp_updates(&[("m-new", 9_000, 20)]);
    rows["Subject"] = json!(OTHER);
    Mock::given(method("GET"))
        .and(path(comp_of(OTHER)))
        .respond_with(ResponseTemplate::new(200).set_body_json(rows))
        .with_priority(1)
        .mount(&h.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/match-details/v1/matches/m-new"))
        .respond_with(ResponseTemplate::new(200).set_body_json(details(
            "m-new",
            "competitive",
            9_000,
        )))
        .with_priority(1)
        .mount(&h.server)
        .await;

    crate::more_info::request(&h.st, OTHER);
    wait_until("the request ends", || {
        matches!(
            state_of(&h, OTHER),
            Some(MoreInfoState::Done | MoreInfoState::Failed)
        )
    })
    .await;
    assert_eq!(
        count(&h.server, "GET", &format!("/mmr/v1/players/{OTHER}")).await,
        1
    );
    assert_eq!(state_of(&h, OTHER), Some(MoreInfoState::Failed));
}

#[tokio::test]
async fn a_request_waits_behind_the_live_cards_own_sync() {
    // Review L4: the live worker still has cards to sync (Agent Select just
    // began): the request's ~22 calls wait for it instead of competing.
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    comp_answers(&h, OTHER).await;
    let worker = {
        let mut live = lock(&h.st.live);
        live.stage = Stage::Pregame;
        live.slots = vec![Slot {
            roster: roster("ally", false),
            db: PlayerDb::default(),
        }];
        live.try_start_worker().expect("the live sync has work")
    };

    crate::more_info::request(&h.st, OTHER);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 0, "waits");

    {
        let mut live = lock(&h.st.live);
        live.synced.insert("ally".to_string());
        live.release_worker(worker);
    }
    wait_until("the request is done", || {
        state_of(&h, OTHER) == Some(MoreInfoState::Done)
    })
    .await;
    assert_eq!(count(&h.server, "GET", &comp_of(OTHER)).await, 1);
}

/// OTHER's match `id` (current act, `start`): OTHER on Blue with `mate`.
fn other_match(id: &str, start: i64, mate: &str) -> Value {
    json!({
        "matchInfo": {
            "matchId": id, "mapId": SPLIT_PATH,
            "gameStartMillis": start, "queueId": "competitive",
            "isRanked": true, "completionState": "Completed"
        },
        "players": [
            {"subject": OTHER, "gameName": "Other", "tagLine": "OTH", "teamId": "Blue",
             "partyId": "p", "characterId": "agent-o",
             "stats": {"score": 4000, "roundsPlayed": 20, "kills": 20, "deaths": 10, "assists": 3}},
            {"subject": mate, "gameName": "Mate", "tagLine": "M8", "teamId": "Blue",
             "partyId": "q", "characterId": "agent-m",
             "stats": {"score": 3000, "roundsPlayed": 20, "kills": 10, "deaths": 15, "assists": 1}}
        ],
        "teams": [
            {"teamId": "Blue", "won": true, "roundsWon": 13},
            {"teamId": "Red", "won": false, "roundsWon": 7}
        ],
        "roundResults": []
    })
}

#[tokio::test]
async fn a_request_after_the_live_cards_sync_brings_the_acts_matches_into_the_open_profile() {
    // The user's report (2026-12-09): pressed or not, the profile shows the
    // same. The live card's sync stores OTHER's newest five competitive
    // matches; the request must add the rest of the act's (up to 20).
    let h = harness().await;
    h.st.set_session(Some(h.session.clone()));
    mount_asset_tables(&h.assets_server).await;
    h.st.ensure_tables(false).await.unwrap();
    let now = now_ms();
    let ids: Vec<String> = (1..=12).map(|i| format!("o{i:02}")).collect();
    let rows: Vec<(&str, i64, i64)> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), now - (i as i64 + 1) * 3_600_000, 18))
        .collect();
    let mut comp = comp_updates(&rows);
    comp["Subject"] = json!(OTHER);
    // Riot's page is the asked range.
    for end in [5usize, 20] {
        let mut page = comp.clone();
        page["Matches"] = json!(comp["Matches"].as_array().unwrap()[..end.min(12)]);
        Mock::given(method("GET"))
            .and(path(comp_of(OTHER)))
            .and(wiremock::matchers::query_param("endIndex", end.to_string()))
            .respond_with(ResponseTemplate::new(200).set_body_json(page))
            .with_priority(1)
            .mount(&h.server)
            .await;
    }
    for (i, (id, start, _)) in rows.iter().enumerate() {
        let mate = if i % 2 == 0 { MATE } else { STRANGER };
        Mock::given(method("GET"))
            .and(path(format!("/match-details/v1/matches/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(other_match(id, *start, mate)))
            .with_priority(1)
            .mount(&h.server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path(format!("/match-history/v1/history/{OTHER}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
        "Subject": OTHER, "History": [
            {"MatchID": "o01", "GameStartTime": rows[0].1, "QueueID": "competitive"},
            {"MatchID": "o02", "GameStartTime": rows[1].1, "QueueID": "competitive"}
        ]})))
        .with_priority(1)
        .mount(&h.server)
        .await;
    let mut rank = mmr();
    rank["Subject"] = json!(OTHER);
    Mock::given(method("GET"))
        .and(path(format!("/mmr/v1/players/{OTHER}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(rank))
        .with_priority(1)
        .mount(&h.server)
        .await;

    // The live card's own sync (rank phase, then matches phase).
    crate::sync::sync_rank(&h.st, &h.session, OTHER)
        .await
        .unwrap();
    crate::sync::sync_matches(&h.st, &h.session, OTHER)
        .await
        .unwrap();

    let before = crate::commands::player_details_with(&h.st, OTHER, false)
        .await
        .unwrap();
    let maps_before = crate::v2::profile::build(&h.st, OTHER.into())
        .await
        .unwrap();

    crate::more_info::request(&h.st, OTHER);
    wait_until("the unlocked page", || {
        h.rec
            .details
            .lock()
            .unwrap()
            .last()
            .is_some_and(|d| d.scope == ProfileScope::Act20)
    })
    .await;
    let after = h.rec.details.lock().unwrap().last().cloned().unwrap();
    let maps_after = crate::v2::profile::build(&h.st, OTHER.into())
        .await
        .unwrap();
    // R222: locked, the page is the last 5 (K/D and HS% not given at all);
    // unlocked, the act's 12 (Recent's Show more reaches 8, the maps and the
    // teammates count the 12 too).
    assert_eq!(
        (before.scope, after.scope),
        (ProfileScope::Last5, ProfileScope::Act20)
    );
    assert_eq!(
        (before.hero_kd, before.hero_hs, before.hero_matches),
        (None, None, 0)
    );
    assert_eq!(after.hero_matches, 12);
    assert!(after.hero_kd.is_some());
    assert_eq!((before.recent.len(), after.recent.len()), (5, 8));
    let games = |m: &opd1_core::wire::ProfileExtras| m.maps.iter().map(|r| r.games).sum::<u32>();
    assert_eq!((games(&maps_before), games(&maps_after)), (5, 12));
    let shared =
        |d: &opd1_core::model::PlayerDetails| d.top_teammates.iter().map(|t| t.count).sum::<u32>();
    assert_eq!((shared(&before), shared(&after)), (5, 12));
}
