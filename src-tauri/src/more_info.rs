//! R216: `Request more information`. A profile opened from Live (Glance
//! included) no longer runs the Riot sync behind Player Details by itself
//! (`commands::player_details`, `sync: false`): its competitive updates, up
//! to 20 match-details and the rank refresh are asked only when the user
//! presses the profile's button. Requests wait in one queue and run one at a
//! time, behind the live cards' own sync (review L4: a request starts once the
//! live worker has no card left to sync, or after 30 s) and the request holds
//! (`RiotSession`'s throttle: a hold is waited out, `Retry-After` in full).
//!
//! Each player's request has a state the UI follows (`"moreInfo"` events, the
//! `more_info` command): queued, loading, done, or failed with a backoff
//! before the button takes a click again. The states survive the drawer's
//! close and a switch to another player; an account change or a new match
//! starting clears them all ([`Registry::reset`]).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use opd1_core::wire::{MoreInfo, MoreInfoMap, MoreInfoState};

use crate::commands::{sync_and_refresh, DETAILS_HOLD_RERUNS};
use crate::logbuf::short;
use crate::rank_retry::HOLD_SLACK;
use crate::state::{lock, now_ms, AppState, SyncClaimed};
use crate::sync::DetailsSync;

/// The first failure's wait before the button takes a click again; each
/// further failure in a row doubles it, up to [`BACKOFF_MAX`].
pub const BACKOFF_FIRST: Duration = Duration::from_secs(15);
pub const BACKOFF_MAX: Duration = Duration::from_secs(120);

/// The wait after the `failures`-th failure in a row (1-based).
pub fn backoff(failures: u32) -> Duration {
    let doubled = BACKOFF_FIRST.saturating_mul(1u32 << failures.saturating_sub(1).min(8));
    doubled.min(BACKOFF_MAX)
}

/// What [`Registry::request`] did with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Queued, and no worker runs: the caller starts one.
    StartWorker,
    /// Queued behind the running worker.
    Queued,
    /// Not queued: the player is already queued, loading or done, or failed
    /// less than its backoff ago.
    Already,
}

/// The requests' states and their queue. Pure: [`AppState::more_info_update`]
/// holds it behind a lock and hands every change to the UI.
#[derive(Debug, Default)]
pub struct Registry {
    /// Bumped by every [`Self::reset`]: a request that was running then
    /// finishes without a state ([`Self::finish`]).
    epoch: u64,
    entries: MoreInfoMap,
    /// Failures in a row per player (the backoff's exponent); a success
    /// clears it.
    failures: HashMap<String, u32>,
    queue: VecDeque<String>,
    /// A worker task is running (it drains the queue, then clears this).
    worker: bool,
}

impl Registry {
    /// Queues `puuid` unless it is already queued, loading or done, or failed
    /// less than its backoff ago. The `bool` is whether the states changed.
    pub fn request(&mut self, puuid: &str, now_ms: i64) -> (Ask, bool) {
        match self.entries.get(puuid) {
            Some(MoreInfo {
                state: MoreInfoState::Failed,
                retry_at_ms,
            }) if retry_at_ms.is_some_and(|at| now_ms < at) => return (Ask::Already, false),
            Some(MoreInfo {
                state: MoreInfoState::Failed,
                ..
            })
            | None => {}
            Some(_) => return (Ask::Already, false),
        }
        self.entries.insert(
            puuid.to_string(),
            MoreInfo {
                state: MoreInfoState::Queued,
                retry_at_ms: None,
            },
        );
        self.queue.push_back(puuid.to_string());
        let ask = if self.worker {
            Ask::Queued
        } else {
            self.worker = true;
            Ask::StartWorker
        };
        (ask, true)
    }

    /// The worker's next request, now loading, with the epoch it runs in;
    /// `None` (and the worker is over) when the queue is empty.
    pub fn next(&mut self) -> (Option<(String, u64)>, bool) {
        let Some(puuid) = self.queue.pop_front() else {
            self.worker = false;
            return (None, false);
        };
        self.entries.insert(
            puuid.clone(),
            MoreInfo {
                state: MoreInfoState::Loading,
                retry_at_ms: None,
            },
        );
        (Some((puuid, self.epoch)), true)
    }

    /// Records how `puuid`'s request ended. Ignored (`false`) when a reset
    /// came after it started: its player is not on record any more.
    pub fn finish(&mut self, puuid: &str, epoch: u64, ok: bool, now_ms: i64) -> bool {
        if epoch != self.epoch {
            return false;
        }
        let entry = if ok {
            self.failures.remove(puuid);
            MoreInfo {
                state: MoreInfoState::Done,
                retry_at_ms: None,
            }
        } else {
            let failures = self.failures.entry(puuid.to_string()).or_insert(0);
            *failures = failures.saturating_add(1);
            let wait = i64::try_from(backoff(*failures).as_millis()).unwrap_or(i64::MAX);
            MoreInfo {
                state: MoreInfoState::Failed,
                retry_at_ms: Some(now_ms.saturating_add(wait)),
            }
        };
        self.entries.insert(puuid.to_string(), entry);
        true
    }

    /// An account change or a new match: every state and every queued
    /// request goes (a running one finishes unrecorded). `true` when there
    /// was something to clear.
    pub fn reset(&mut self) -> bool {
        self.epoch = self.epoch.wrapping_add(1);
        self.failures.clear();
        self.queue.clear();
        let had = !self.entries.is_empty();
        self.entries.clear();
        had
    }

    /// R221: `puuid`'s request is done (its profile shows the act's stats).
    pub fn is_done(&self, puuid: &str) -> bool {
        self.entries
            .get(puuid)
            .is_some_and(|e| e.state == MoreInfoState::Done)
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn snapshot(&self) -> MoreInfoMap {
        self.entries.clone()
    }
}

/// Queues `puuid`'s request and starts the worker when none runs.
pub fn request(st: &Arc<AppState>, puuid: &str) {
    let ask = st.more_info_update(|r| r.request(puuid, now_ms()));
    match ask {
        Ask::StartWorker => {
            log::debug!("more info: {} queued, worker started", short(puuid));
            let st = st.clone();
            tauri::async_runtime::spawn(async move { worker(st).await });
        }
        Ask::Queued => log::debug!("more info: {} queued", short(puuid)),
        Ask::Already => {}
    }
}

/// Runs the queue one request at a time until it is empty.
async fn worker(st: Arc<AppState>) {
    while let Some((puuid, epoch)) = st.more_info_update(Registry::next) {
        // Its own task, so a panic in the sync fails this request instead of
        // leaving the queue without a worker.
        let ok = {
            let (st, puuid) = (st.clone(), puuid.clone());
            tauri::async_runtime::spawn(async move { run(&st, &puuid, epoch).await })
                .await
                .unwrap_or(false)
        };
        log::debug!(
            "more info: {} {}",
            short(&puuid),
            if ok { "done" } else { "failed" }
        );
        let recorded = st.more_info_update(|r| {
            let recorded = r.finish(&puuid, epoch, ok, now_ms());
            (recorded, recorded)
        });
        // R221: done, the open profile moves from its last 5 to the act's
        // matches (`AppState::profile_scope` reads the registry).
        if ok && recorded {
            crate::details::refresh(&st, &puuid).await;
        }
    }
}

/// One request: the Player Details sync (`commands::sync_and_refresh`), run
/// again after a request hold at most [`DETAILS_HOLD_RERUNS`] times. `true`
/// when it got the player's data, or found it synced in the last 120 s.
async fn run(st: &Arc<AppState>, puuid: &str, epoch: u64) -> bool {
    behind_the_live_cards(st).await;
    if st.more_info_epoch() != epoch {
        return false;
    }
    let mut reruns = 0;
    loop {
        match claim(st, puuid, epoch).await {
            Claim::Mine => {}
            Claim::Synced => return true,
            Claim::Reset => return false,
        }
        let Some(session) = st.session() else {
            st.release_details_sync(puuid);
            return false;
        };
        match sync_and_refresh(st, &session, puuid).await {
            Ok(DetailsSync::Done) => {
                st.finish_details_sync(puuid);
                return true;
            }
            Err(_) | Ok(DetailsSync::Failed) => {
                st.release_details_sync(puuid);
                return false;
            }
            Ok(DetailsSync::Held(left)) => {
                st.release_details_sync(puuid);
                if reruns >= DETAILS_HOLD_RERUNS {
                    return false;
                }
                reruns += 1;
                log::debug!(
                    "more info: {} waits for the hold ({left:?} left)",
                    short(puuid)
                );
                tokio::time::sleep(left + HOLD_SLACK).await;
                // A reset meanwhile: the request is not on record any more.
                if st.more_info_epoch() != epoch {
                    return false;
                }
            }
        }
    }
}

/// Review L4: the longest a request waits for the live cards' own sync.
const LIVE_WAIT_MAX: Duration = Duration::from_secs(30);
const LIVE_WAIT_STEP: Duration = Duration::from_millis(250);

/// Review L4: while the live worker still has cards to sync (a names, matches
/// or due rank-retry job), a request waits, so its competitive updates, up to
/// 20 match-details and rank refresh do not compete with the cards on screen
/// for the same rate tokens. Bounded: a card that never syncs (a player whose
/// calls keep failing) holds a request back [`LIVE_WAIT_MAX`] at most.
async fn behind_the_live_cards(st: &AppState) {
    let start = tokio::time::Instant::now();
    while start.elapsed() < LIVE_WAIT_MAX {
        {
            let live = lock(&st.live);
            if !(live.worker_running() && live.live_job_pending()) {
                return;
            }
        }
        tokio::time::sleep(LIVE_WAIT_STEP).await;
    }
}

/// How a request's wait for the sync claim ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Claim {
    /// The request runs the sync.
    Mine,
    /// Synced in the last 120 s (an open from History or Saved, or an
    /// earlier request): what is stored is fresh.
    Synced,
    /// A reset came while it waited: the request is not on record any more.
    Reset,
}

/// How often a request waiting for another task's sync looks again without
/// a wake-up: a sync that never ended (a panic) keeps its claim "running"
/// until the claim expires.
const RUNNING_RECHECK: Duration = Duration::from_secs(5);

/// Takes `puuid`'s 120 s sync claim for this request. Another open's sync
/// running right now is waited for: kept (it got the data) the request is
/// done; given back (it failed, or a hold stopped it) the request takes the
/// claim and runs the sync itself. Never reports a running sync as done.
async fn claim(st: &AppState, puuid: &str, epoch: u64) -> Claim {
    loop {
        let ended = st.on_details_sync_end();
        tokio::pin!(ended);
        ended.as_mut().enable();
        match st.try_claim_details_sync(puuid) {
            SyncClaimed::Mine => return Claim::Mine,
            SyncClaimed::Synced => return Claim::Synced,
            SyncClaimed::Running => {
                let _ = tokio::time::timeout(RUNNING_RECHECK, ended).await;
                if st.more_info_epoch() != epoch {
                    return Claim::Reset;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "bbbbbbbb-0000-4000-8000-000000000002";

    fn state(r: &Registry, puuid: &str) -> Option<MoreInfoState> {
        r.snapshot().get(puuid).map(|e| e.state)
    }

    #[test]
    fn the_first_request_starts_the_worker_and_the_next_queues_behind_it() {
        let mut r = Registry::default();
        assert_eq!(r.request(A, 0), (Ask::StartWorker, true));
        assert_eq!(r.request(B, 0), (Ask::Queued, true));
        assert_eq!(state(&r, A), Some(MoreInfoState::Queued));
        assert_eq!(r.next(), (Some((A.to_string(), 0)), true));
        assert_eq!(state(&r, A), Some(MoreInfoState::Loading));
        assert_eq!(state(&r, B), Some(MoreInfoState::Queued));
    }

    #[test]
    fn a_player_queued_loading_or_done_is_not_queued_again() {
        let mut r = Registry::default();
        r.request(A, 0);
        assert_eq!(r.request(A, 0), (Ask::Already, false), "queued");
        r.next();
        assert_eq!(r.request(A, 0), (Ask::Already, false), "loading");
        assert!(r.finish(A, 0, true, 0));
        assert_eq!(state(&r, A), Some(MoreInfoState::Done));
        assert_eq!(r.request(A, 0), (Ask::Already, false), "done");
        assert_eq!(r.next(), (None, false), "one sync for three clicks");
    }

    #[test]
    fn a_failure_waits_out_its_backoff_and_each_failure_in_a_row_doubles_it() {
        let mut r = Registry::default();
        r.request(A, 0);
        r.next();
        assert!(r.finish(A, 0, false, 1_000));
        let e = r.snapshot()[A].clone();
        assert_eq!(e.state, MoreInfoState::Failed);
        assert_eq!(e.retry_at_ms, Some(16_000));
        assert_eq!(
            r.request(A, 15_999),
            (Ask::Already, false),
            "still backing off"
        );
        // The worker drained the queue meanwhile: the retry starts one again.
        assert_eq!(r.next(), (None, false));
        assert_eq!(r.request(A, 16_000), (Ask::StartWorker, true));
        r.next();
        assert!(r.finish(A, 0, false, 20_000));
        assert_eq!(
            r.snapshot()[A].retry_at_ms,
            Some(50_000),
            "30 s after a second failure"
        );
        // A success clears the run of failures.
        r.request(A, 50_000);
        r.next();
        assert!(r.finish(A, 0, true, 60_000));
        assert_eq!(r.snapshot()[A].retry_at_ms, None);
        assert!(!r.failures.contains_key(A));
    }

    #[test]
    fn the_backoff_doubles_up_to_two_minutes() {
        let secs: Vec<u64> = (1..=6).map(|f| backoff(f).as_secs()).collect();
        assert_eq!(secs, [15, 30, 60, 120, 120, 120]);
        assert_eq!(backoff(u32::MAX), BACKOFF_MAX);
    }

    #[test]
    fn a_reset_clears_every_state_and_the_queue_and_a_running_request_ends_unrecorded() {
        let mut r = Registry::default();
        r.request(A, 0);
        r.request(B, 0);
        let (Some((running, epoch)), _) = r.next() else {
            panic!("A runs");
        };
        assert!(r.reset());
        assert!(r.snapshot().is_empty());
        assert!(!r.finish(&running, epoch, true, 0), "ended after the reset");
        assert!(r.snapshot().is_empty());
        // B was dropped from the queue; the worker ends at its next look.
        assert_eq!(r.next(), (None, false));
        assert!(!r.reset(), "nothing left to clear");
        // A request after the reset counts in the new epoch.
        assert_eq!(r.request(A, 0), (Ask::StartWorker, true));
        assert_eq!(r.next(), (Some((A.to_string(), r.epoch())), true));
    }

    #[test]
    fn a_request_during_a_reset_running_job_waits_for_the_same_worker() {
        let mut r = Registry::default();
        r.request(A, 0);
        r.next();
        r.reset();
        // The old worker is still running A: a new request queues behind it.
        assert_eq!(r.request(B, 0), (Ask::Queued, true));
        assert_eq!(r.next().0.map(|(p, _)| p), Some(B.to_string()));
    }
}
