//! Tauri shell for OPD1 TRCKER: setup and wiring only.
//!
//! - `logbuf` — the 500-line in-memory log (`copy_log`; the UI's own lines
//!   arrive through `ui_log`)
//! - `state` — shared state, the live model, `"live"` emission
//! - `poll` — the live poll loop (stage machine)
//! - `sync` — per-player cached-first sync + the roster worker
//! - `roster` — pure roster/stage decisions (unit-tested)
//! - `store` — DB helpers over `opd1_core::db::repo::Repo`
//! - `details` — Player Details assembly
//! - `match_details` — Match Details scoreboard (DB read + fetch-once)
//! - `my_stats` — My Stats' DB-only computation and its `"mystats"` push
//! - `imgproto` — the `img` URI scheme
//! - `commands` — IPC commands
//! - `startup_notice` — the native message when setup fails (R221)
//! - `v2` — the redesign's commands, one file per area (R189)
//! - `single_instance` — one running copy; a later launch shows it (review H1)

mod commands;
mod details;
mod imgproto;
mod logbuf;
mod match_details;
mod more_info;
mod my_stats;
#[cfg(test)]
mod pipeline_tests;
mod poll;
mod rank_retry;
mod roster;
mod single_instance;
mod state;
mod store;
mod sync;
mod v2;

// R221: the native message when setup fails.
mod startup_notice;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;

use opd1_core::db::open_db;
use opd1_core::db::repo::Repo;
use opd1_riot::assets::AssetCache;

use crate::state::{lock, AppState, EventSink};
use crate::store::{load_player_db, SELF_PUUID_KEY};

/// Opens the DB at `app_data_dir/data/opd1.sqlite` (the installer keeps
/// `data\`), the asset cache at `app_cache_dir/assets/` (the installer
/// wipes it), and builds the shared state.
fn init_state(app: &tauri::App) -> Result<Arc<AppState>, Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    let cache_dir = app.path().app_cache_dir()?;
    build_state(Box::new(app.handle().clone()), &data_dir, &cache_dir)
}

/// [`init_state`] without the Tauri app: where the events go and the two
/// directories are arguments (the startup tests build a state from a DB left
/// by an earlier run). The user's puuid is read back from the DB here, so a
/// start with VALORANT closed already knows whose card and stats to show.
fn build_state(
    sink: Box<dyn EventSink>,
    data_dir: &Path,
    cache_dir: &Path,
) -> Result<Arc<AppState>, Box<dyn std::error::Error>> {
    let db_dir: PathBuf = data_dir.join("data");
    std::fs::create_dir_all(&db_dir)?;
    let conn = open_db(&db_dir.join("opd1.sqlite"))
        .map_err(|e| startup_notice::DbOpenFailed(e.to_string()))?;
    let repo = Repo::new(conn);

    build_state_with(
        sink,
        repo,
        AssetCache::new(cache_dir.join("assets")),
        data_dir,
    )
}

/// [`build_state`] after the DB is open, with the asset cache an argument
/// (the simulator's offline test points it at a dead base).
fn build_state_with(
    sink: Box<dyn EventSink>,
    repo: Repo,
    assets: AssetCache,
    data_dir: &Path,
) -> Result<Arc<AppState>, Box<dyn std::error::Error>> {
    let self_puuid = repo.get_state(SELF_PUUID_KEY)?;
    let st = Arc::new(AppState::new(
        sink,
        repo,
        assets,
        data_dir.join("debug"),
        self_puuid.clone(),
    ));

    // The Closed-stage snapshot (the user's own card from the DB) is ready
    // before the UI can ask `live_state()`.
    if let Some(me) = self_puuid {
        let db = st.db_blocking(|repo| load_player_db(repo, Some(&me), &me));
        if let Some(slot) = db.and_then(|db| state::closed_self_slot(&me, db)) {
            lock(&st.live).slots = vec![slot];
        }
    }
    st.publish();
    Ok(st)
}

/// A setup error ends the app before any window shows (Tauri panics on it),
/// and the log lives only in memory, so Ctrl+Shift+L can never copy it. The
/// log is written to `startup-error.log` in the app data folder first
/// (`%APPDATA%\com.opd1.trcker`, until the next reinstall clears it), so the user can send it.
/// R221: then a native message box says so (`startup_notice`); `db` when the
/// DB could not be opened.
fn startup_failed(app: &tauri::App, e: &dyn std::fmt::Display) {
    report_startup_failure(app, e, false);
}

/// [`startup_failed`], with `db` saying the DB could not be opened.
fn report_startup_failure(app: &tauri::App, e: &dyn std::fmt::Display, db: bool) {
    log::error!("setup failed: {e}");
    let log = app.path().app_data_dir().ok().and_then(|dir| {
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("startup-error.log");
        std::fs::write(&path, logbuf::snapshot()).ok().map(|_| path)
    });
    startup_notice::show(&startup_notice::message(db, log.as_deref()));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logbuf::init();
    log::info!("OPD1 TRCKER {} starting", env!("CARGO_PKG_VERSION"));

    // Review H1: a copy is already running (in the tray after autostart, most
    // often): it shows its window, and this launch ends before it builds
    // anything (no second poll loop, worker, tray icon or DB writer).
    let primary = match single_instance::claim(single_instance::EVENT_NAME) {
        single_instance::Launch::First(primary) => primary,
        single_instance::Launch::Second(running) => {
            let minimized = std::env::args().any(|a| a == v2::window::MINIMIZED_ARG);
            if single_instance::second_launch(minimized) == single_instance::SecondLaunch::ShowFirst
            {
                running.show_first();
            }
            return;
        }
    };

    tauri::Builder::default()
        // R189: saved-player toasts (`v2::window::notify_saved_player`).
        .plugin(tauri_plugin_notification::init())
        // R189: the title bar's × hides to the tray or quits.
        .on_window_event(v2::window::on_window_event)
        .register_asynchronous_uri_scheme_protocol("img", |ctx, request, responder| {
            let Some(st) = ctx.app_handle().try_state::<Arc<AppState>>() else {
                responder.respond(
                    tauri::http::Response::builder()
                        .status(tauri::http::StatusCode::SERVICE_UNAVAILABLE)
                        .body(Vec::new())
                        .unwrap_or_default(),
                );
                return;
            };
            let st = st.inner().clone();
            let method = request.method().as_str().to_string();
            let path = imgproto::request_path(request.uri());
            tauri::async_runtime::spawn(async move {
                responder.respond(imgproto::serve(st, method, path).await);
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::meta,
            commands::live_state,
            commands::player_details,
            commands::close_details,
            commands::request_more_info,
            commands::more_info,
            commands::match_details,
            commands::close_match,
            commands::my_stats,
            commands::copy_log,
            commands::ui_log,
            commands::dump_raw,
            v2::status::app_status,
            v2::status::retry_now,
            v2::status::launch_valorant,
            v2::marks::player_marks,
            v2::marks::saved_players,
            v2::marks::set_saved,
            v2::marks::set_note,
            v2::marks::dismiss_smurf,
            v2::history::match_history,
            v2::settings::get_settings,
            v2::settings::set_settings,
            v2::ascii::ascii_list,
            v2::ascii::ascii_save,
            v2::ascii::ascii_delete,
            v2::appinfo::app_info,
            v2::collection::collection,
            v2::profile::profile_extras,
            v2::window::set_glance,
        ])
        .setup(|app| {
            let started = std::time::Instant::now();
            let st = init_state(app).inspect_err(|e| {
                report_startup_failure(app, e, e.is::<startup_notice::DbOpenFailed>())
            })?;
            log::info!("setup: state ready in {} ms", started.elapsed().as_millis());
            app.manage(st.clone());
            // R189: autostart plugin, tray, stored window settings, `--minimized`.
            v2::window::setup(app, &st).inspect_err(|e| startup_failed(app, e))?;
            // Review H1: a later launch of the app shows this window.
            let shown = app.handle().clone();
            primary.on_show(move || v2::window::show_main(&shown));
            // R189: "Saved player in my match" — the poll loop decides when
            // (once per player per match, `savedAlert` on); the toast reads
            // the `sound` setting when it fires. A weak handle, so the hook
            // stored on the state does not keep the state alive. The hook is
            // called from the async poll loop, so the DB read and the toast
            // run on the blocking pool (`db_blocking` locks the repo).
            let handle = app.handle().clone();
            let weak = Arc::downgrade(&st);
            st.set_alert_hook(Box::new(move |name, note| {
                let (handle, weak) = (handle.clone(), weak.clone());
                let (name, note) = (name.to_string(), note.to_string());
                tauri::async_runtime::spawn_blocking(move || {
                    let settings = weak
                        .upgrade()
                        .and_then(|st| st.db_blocking(v2::settings::load));
                    // The poll loop reads `savedAlert` once per match: a
                    // switch-off since then still silences this one.
                    if settings.as_ref().is_some_and(|s| !s.saved_alert) {
                        return;
                    }
                    let sound = settings.is_some_and(|s| s.sound);
                    v2::window::notify_saved_player(&handle, &name, &note, sound);
                });
            }));

            // Asset tables (agent/map/tier names, acts) once at start —
            // from disk when valorant-api's version is unchanged.
            let tables_st = st.clone();
            tauri::async_runtime::spawn(async move {
                if tables_st.ensure_tables(false).await.is_ok() {
                    tables_st.publish();
                    // B2: the acts are known now: My Stats, if the DB has the
                    // user's puuid, becomes computable (once, at startup).
                    my_stats::notify(&tables_st);
                }
            });
            // B2: the slow tick (every 15 minutes) that keeps what depends on
            // the clock alone current; the push's byte dedup makes it free.
            my_stats::start_periodic(&st);
            poll::start(st);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod startup_tests {
    use super::*;
    use crate::pipeline_tests::{ACT, ME};
    use crate::state::{now_ms, EventSink};
    use crate::store::{save_player, PlayerUpdate};
    use opd1_core::model::{LiveState, MatchDetailsView, PlayerDetails};
    use opd1_core::stats::Act;

    struct Quiet;

    impl EventSink for Quiet {
        fn live(&self, _: &LiveState) {}
        fn details(&self, _: &PlayerDetails) {}
        fn match_view(&self, _: &MatchDetailsView) {}
    }

    /// A data dir as an earlier run left it: the DB with the user's puuid and
    /// their `players` row.
    fn earlier_run(dir: &Path, puuid: Option<&str>) {
        let db_dir = dir.join("data");
        std::fs::create_dir_all(&db_dir).unwrap();
        let repo = Repo::new(open_db(&db_dir.join("opd1.sqlite")).unwrap());
        if let Some(puuid) = puuid {
            repo.set_state(SELF_PUUID_KEY, puuid).unwrap();
            save_player(
                repo.conn(),
                &PlayerUpdate {
                    puuid: puuid.into(),
                    name: Some(("Me".into(), "OPD1".into())),
                    account_level: 87,
                    card_id: "card".into(),
                },
                now_ms(),
            )
            .unwrap();
        }
    }

    fn the_act() -> Vec<Act> {
        vec![Act {
            id: ACT.into(),
            name: "ACT V".into(),
            episode_name: "V26".into(),
            start_ms: now_ms() - 30 * 86_400_000,
            end_ms: now_ms() + 30 * 86_400_000,
        }]
    }

    #[tokio::test]
    async fn a_start_with_valorant_closed_knows_the_user_from_the_db() {
        // The Closed stage shows the user's own card and My Stats is
        // computable, with no Riot client around: the puuid comes back from
        // the DB at startup.
        let dir = tempfile::tempdir().unwrap();
        earlier_run(dir.path(), Some(ME));

        let st = build_state(Box::new(Quiet), dir.path(), &dir.path().join("cache")).unwrap();

        assert_eq!(lock(&st.live).self_puuid.as_deref(), Some(ME));
        let live = st.live_state();
        assert_eq!(live.players.len(), 1, "the user's own card, from the DB");
        assert_eq!(live.players[0].puuid, ME);
        // The act comes from the asset tables (loaded after startup).
        assert!(
            my_stats::compute(&st).await.unwrap().is_none(),
            "no act yet"
        );
        st.set_acts_for_test(the_act());
        assert!(my_stats::compute(&st).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn a_first_start_has_no_user_and_no_my_stats() {
        let dir = tempfile::tempdir().unwrap();
        earlier_run(dir.path(), None);

        let st = build_state(Box::new(Quiet), dir.path(), &dir.path().join("cache")).unwrap();
        st.set_acts_for_test(the_act());

        assert_eq!(lock(&st.live).self_puuid, None);
        assert!(st.live_state().players.is_empty());
        assert!(my_stats::compute(&st).await.unwrap().is_none());
    }

    #[test]
    fn a_db_from_a_newer_build_fails_startup_as_a_db_failure_and_is_left_alone() {
        // R221 (review S2/L10): the refusal is unchanged (no migration, no
        // repair), and it is told apart from other setup errors so the
        // message box can say what happened.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("opd1.sqlite");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();

        let err = build_state(Box::new(Quiet), dir.path(), &dir.path().join("cache"))
            .err()
            .expect("a newer schema is refused");

        assert!(err.is::<startup_notice::DbOpenFailed>(), "{err}");
        assert!(
            err.to_string().contains("unsupported schema version 99"),
            "{err}"
        );
        let version: i64 = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 99, "the file is not touched");
    }
}
