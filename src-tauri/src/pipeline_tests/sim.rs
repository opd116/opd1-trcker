//! The live-match simulator: the whole app, run on the user's real captures
//! (`testdata/captures/2026-12-03/`, R215) instead of a running VALORANT.
//!
//! Everything is the shipped code except Riot itself:
//!
//! - the app state is built by `build_state`, the same function the app's
//!   own startup calls (a real SQLite file, the real valorant-api asset and
//!   image cache, the real log ring);
//! - the real poll loop's connected ticks run at their real pace, on a real
//!   `RiotSession` at the production request rate;
//! - the Riot client (local and remote) is a mock server that answers each
//!   call with what Riot answered when the user captured that stage
//!   (`replay::Replay`), and 404 for a call the capture tool did not save;
//! - the UI is the real Svelte app in Chromium (WebView2 is Chromium too),
//!   whose `invoke`, events and `img` scheme reach this process through a
//!   small HTTP bridge instead of Tauri's IPC (`ui/tests/sim/`).
//!
//! The stage the "game" is in changes when the driver asks
//! (`POST /stage {"stage":"3-competitive"}`): the next presence read sees
//! that stage's capture, exactly as the poll loop would notice the real game
//! move on. Run it alone (it serves until killed):
//!
//! ```text
//! cargo test -p opd1-trcker sim_server -- --ignored --nocapture
//! ```
//!
//! `OPD1_SIM_PORT` (default 4517) is the bridge's port; `OPD1_SIM_CACHE`
//! (default `target/sim-cache`) keeps valorant-api's tables and images
//! between runs. Every run starts with an empty DB, like a fresh install.
//! `docs/simulation.md` describes the routes and the UI side.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use wiremock::matchers::path_regex;
use wiremock::{Mock, MockServer, Request};

use opd1_core::db::open_db;
use opd1_core::db::repo::Repo;
use opd1_core::model::{LiveState, MatchDetailsView, MyStats, PlayerDetails};
use opd1_core::wire::{AppStatus, MoreInfoMap, PlayerMarks, Settings};
use opd1_riot::assets::{AssetCache, Meta};
use opd1_riot::session::{ConnectOverrides, RiotSession};

use super::replay::{incognito_in, known_names, Bundle, Replay};
use super::{mock_riot, write_client_files};
use crate::poll::Poller;
use crate::state::{AppState, EventSink, SIM_CLOCK_SHIFT_MS};

/// The captured stages, in the order the user played them.
pub(super) const STAGES: [&str; 4] = ["1-menus", "2-deathmatch", "3-competitive", "4-agentselect"];

/// How long `GET /events` waits for a new event before answering empty.
const LONG_POLL: Duration = Duration::from_secs(20);

/// One emitted event: its number, name and payload.
type Event = (u64, &'static str, Value);

/// Every event the app emitted, numbered from 1, for the UI to fetch.
#[derive(Default)]
struct Bus {
    events: Mutex<(u64, VecDeque<Event>)>,
    wake: Notify,
}

impl Bus {
    fn push<T: serde::Serialize>(&self, name: &'static str, payload: &T) {
        let payload = serde_json::to_value(payload).unwrap_or(Value::Null);
        {
            let mut ev = self.events.lock().unwrap();
            ev.0 += 1;
            let id = ev.0;
            ev.1.push_back((id, name, payload));
            // A run lasts minutes; keep the newest few thousand.
            while ev.1.len() > 5_000 {
                ev.1.pop_front();
            }
        }
        self.wake.notify_waiters();
    }

    fn after(&self, last: u64) -> Vec<Value> {
        let ev = self.events.lock().unwrap();
        ev.1.iter()
            .filter(|(id, _, _)| *id > last)
            .map(|(id, name, p)| json!({"id": id, "event": name, "payload": p}))
            .collect()
    }
}

/// The app's events, as `AppHandle`'s sink emits them (same names).
struct BusSink(Arc<Bus>);

impl EventSink for BusSink {
    fn live(&self, state: &LiveState) {
        self.0.push("live", state);
    }
    fn details(&self, details: &PlayerDetails) {
        self.0.push("details", details);
    }
    fn match_view(&self, view: &MatchDetailsView) {
        self.0.push("match", view);
    }
    fn meta(&self, meta: &Meta) {
        self.0.push("meta", meta);
    }
    fn my_stats(&self, stats: &MyStats) {
        self.0.push("mystats", stats);
    }
    fn status(&self, status: &AppStatus) {
        self.0.push("status", status);
    }
    fn marks(&self, marks: &PlayerMarks) {
        self.0.push("marks", marks);
    }
    fn settings(&self, settings: &Settings) {
        self.0.push("settings", settings);
    }
    fn more_info(&self, states: &MoreInfoMap) {
        self.0.push("moreInfo", states);
    }
}

struct Sim {
    st: Arc<AppState>,
    bus: Arc<Bus>,
    replay: Arc<Mutex<Replay>>,
    riot: MockServer,
    /// Calls the UI made that the simulator does not serve (window plugin,
    /// …): (command, args), for the driver to check.
    ignored: Mutex<Vec<(String, Value)>>,
    /// The app's clock follows the stage's capture time (the server only:
    /// the shift is process-wide, so a test running beside others keeps the
    /// real clock).
    shift_clock: bool,
}

fn arg_str(args: &Value, k: &str) -> Result<String, String> {
    args[k]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("missing argument {k}"))
}

fn to_json<T: serde::Serialize>(r: Result<T, String>) -> Result<Value, String> {
    r.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
}

impl Sim {
    /// One `invoke`, answered by the same function the Tauri command calls.
    /// Arguments arrive as the UI sends them (camelCase, Tauri's rename).
    async fn invoke(&self, cmd: &str, args: Value) -> Result<Value, String> {
        let st = &self.st;
        match cmd {
            "meta" => {
                st.ensure_tables(false).await?;
                to_json(st.assets.meta().map_err(|e| e.to_string()))
            }
            "live_state" => to_json(Ok(st.live_state())),
            "player_details" => {
                let sync = args["sync"].as_bool().unwrap_or(true);
                to_json(
                    crate::commands::player_details_with(st, &arg_str(&args, "puuid")?, sync).await,
                )
            }
            "request_more_info" => {
                crate::more_info::request(st, &arg_str(&args, "puuid")?);
                Ok(Value::Null)
            }
            "more_info" => to_json(Ok(st.more_info_snapshot())),
            "close_details" => {
                crate::commands::close_details_key_for(st, args["puuid"].as_str());
                Ok(Value::Null)
            }
            "close_match" => {
                crate::commands::close_match_key_for(st, args["matchId"].as_str());
                Ok(Value::Null)
            }
            "match_details" => to_json(
                crate::match_details::load(
                    st,
                    &arg_str(&args, "matchId")?,
                    &arg_str(&args, "focusPuuid")?,
                )
                .await,
            ),
            "my_stats" => to_json(crate::commands::build_my_stats(st).await),
            "copy_log" => to_json(Ok(crate::commands::log_text(st))),
            "ui_log" => {
                crate::commands::ui_log(arg_str(&args, "level")?, arg_str(&args, "message")?);
                Ok(Value::Null)
            }
            "app_status" => to_json(Ok(st.status())),
            "retry_now" => {
                st.request_retry();
                Ok(Value::Null)
            }
            "player_marks" => to_json(crate::v2::marks::marks_now(st).await),
            "saved_players" => to_json(crate::v2::marks::saved_players_for(st).await),
            "set_saved" => to_json(
                crate::v2::marks::set_saved_for(
                    st,
                    arg_str(&args, "puuid")?,
                    args["saved"].as_bool().unwrap_or(false),
                )
                .await,
            ),
            "set_note" => to_json(
                crate::v2::marks::set_note_for(
                    st,
                    arg_str(&args, "puuid")?,
                    arg_str(&args, "note")?,
                )
                .await,
            ),
            "dismiss_smurf" => {
                to_json(crate::v2::marks::dismiss_smurf_for(st, arg_str(&args, "puuid")?).await)
            }
            "match_history" => {
                let queue =
                    serde_json::from_value(args["queue"].clone()).map_err(|e| e.to_string())?;
                let n = |k: &str| args[k].as_u64().unwrap_or(0) as u32;
                to_json(
                    crate::v2::history::match_history_for(st, queue, n("offset"), n("limit")).await,
                )
            }
            "get_settings" => to_json(
                st.db(crate::v2::settings::load)
                    .await
                    .ok_or_else(|| "settings unavailable".to_string()),
            ),
            "ascii_list" => to_json(
                st.db(|repo| repo.ascii_list())
                    .await
                    .ok_or_else(|| "gallery unavailable".to_string()),
            ),
            "ascii_save" => {
                let (title, raw) = opd1_core::db::marks::check_ascii(
                    &arg_str(&args, "title")?,
                    &arg_str(&args, "raw")?,
                )
                .map_err(|e| e.to_string())?;
                let now = crate::state::now_ms();
                to_json(
                    st.db(move |repo| repo.ascii_save(&title, &raw, now))
                        .await
                        .ok_or_else(|| "art not stored".to_string()),
                )
            }
            "ascii_delete" => {
                let id = args["id"].as_i64().ok_or("missing argument id")?;
                to_json(
                    st.db(move |repo| repo.ascii_delete(id))
                        .await
                        .map(|_| ())
                        .ok_or_else(|| "art not deleted".to_string()),
                )
            }
            // Stored and pushed like the app does; the window side effects
            // (autostart, tray) have no window here.
            "set_settings" => {
                let settings: Settings =
                    serde_json::from_value(args["settings"].clone()).map_err(|e| e.to_string())?;
                let json = serde_json::to_string(&settings).map_err(|e| e.to_string())?;
                st.db(move |repo| repo.set_state(crate::v2::settings::SETTINGS_KEY, &json))
                    .await
                    .ok_or_else(|| "settings not stored".to_string())?;
                st.emit_settings(&settings);
                to_json(Ok(settings))
            }
            "app_info" => to_json(crate::v2::appinfo::app_info_for(st).await),
            "collection" => to_json(crate::v2::collection::collection_for(st).await),
            "profile_extras" => {
                to_json(crate::v2::profile::build(st, arg_str(&args, "puuid")?).await)
            }
            // The window is the browser's viewport: the driver sizes it.
            "set_glance" => {
                self.ignored.lock().unwrap().push((cmd.into(), args));
                Ok(Value::Null)
            }
            _ => {
                self.ignored.lock().unwrap().push((cmd.into(), args));
                Err(format!("{cmd}: not served by the simulator"))
            }
        }
    }

    /// Moves the "game" to a captured stage and wakes the poll loop, which
    /// reads the new presence at once (as "Retry now" makes it).
    fn set_stage(&self, label: &str) -> Result<Value, String> {
        let i = STAGES
            .iter()
            .position(|s| *s == label)
            .ok_or_else(|| format!("unknown stage {label}; one of {STAGES:?}"))?;
        let captured_at = {
            let mut r = self.replay.lock().unwrap();
            r.current = i;
            r.stages[i].captured_at.clone()
        };
        let at_ms = chrono::DateTime::parse_from_rfc3339(&captured_at)
            .map_err(|e| format!("{label}: capturedAtUtc {captured_at:?}: {e}"))?
            .timestamp_millis();
        if self.shift_clock {
            // The app's clock jumps to the moment of the capture (and runs on
            // from there), as if the user were playing it now.
            let real = crate::state::now_ms() - SIM_CLOCK_SHIFT_MS.load(Ordering::Relaxed);
            SIM_CLOCK_SHIFT_MS.store(at_ms - real, Ordering::Relaxed);
        }
        self.st.request_retry();
        Ok(json!({"stage": label, "capturedAtMs": at_ms}))
    }

    /// The driver's view of the run: the stage, every Riot call by path, the
    /// name-service asks, the calls the simulator ignored.
    async fn report(&self) -> Value {
        let calls: Vec<Value> = self
            .riot
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .map(|r: &Request| json!({"method": r.method.as_str(), "path": r.url.path()}))
            .collect();
        // The Riot IDs the captures hold for the players hidden in the
        // current stage, unless the card shows a remembered name (R145): no
        // screen may carry them (`checkHiddenIntegrity`).
        let live = self.st.live_state();
        let r = self.replay.lock().unwrap();
        let hidden: Vec<String> = incognito_in(&r.stages[r.current])
            .into_iter()
            .filter(|p| p.as_str() != super::ME)
            .filter(|p| {
                !live.players.iter().any(|c| {
                    &c.puuid == p
                        && matches!(
                            c.name,
                            opd1_core::model::Field::Value(
                                opd1_core::model::DisplayName::Remembered { .. }
                            )
                        )
                })
            })
            .filter_map(|p| r.names.get(&p).map(|(n, t)| format!("{n}#{t}")))
            .collect();
        // R150: a name-service ask that named a player incognito in the
        // stage it was sent in.
        let leaks: Vec<Value> = r
            .asks
            .iter()
            .filter_map(|(label, asked)| {
                let b = r.stages.iter().find(|b| &b.label == label)?;
                let hidden = incognito_in(b);
                let leaked: Vec<&String> = asked.iter().filter(|p| hidden.contains(*p)).collect();
                (!leaked.is_empty()).then(|| json!({"stage": label, "puuids": leaked}))
            })
            .collect();
        json!({
            "nameLeaks": leaks,
            "hiddenNames": hidden,
            "stage": STAGES[r.current],
            "riotCalls": calls,
            "nameAsks": r.asks.iter().map(|(l, a)| json!({"stage": l, "puuids": a})).collect::<Vec<_>>(),
            "ignored": self.ignored.lock().unwrap().iter().map(|(c, a)| json!({"cmd": c, "args": a})).collect::<Vec<_>>(),
        })
    }
}

// -- the HTTP bridge ------------------------------------------------------

struct HttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
}

async fn read_request(sock: &mut TcpStream) -> Option<HttpRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = sock.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 1 << 20 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let len = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buf[head_end..].to_vec();
    while body.len() < len {
        let n = sock.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    Some(HttpRequest { method, path, body })
}

async fn respond(sock: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: content-type\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes()).await;
    let _ = sock.write_all(body).await;
    let _ = sock.shutdown().await;
}

async fn respond_json(sock: &mut TcpStream, status: u16, v: &Value) {
    respond(sock, status, "application/json", v.to_string().as_bytes()).await;
}

async fn serve_one(sim: Arc<Sim>, mut sock: TcpStream) {
    let Some(req) = read_request(&mut sock).await else {
        return;
    };
    if req.method == "OPTIONS" {
        return respond(&mut sock, 204, "text/plain", b"").await;
    }
    let (route, query) = req.path.split_once('?').unwrap_or((&req.path, ""));
    let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
    match (req.method.as_str(), route) {
        ("GET", "/health") => respond_json(&mut sock, 200, &json!({"ok": true})).await,
        ("POST", "/invoke") => {
            let cmd = body["cmd"].as_str().unwrap_or_default().to_string();
            match sim.invoke(&cmd, body["args"].clone()).await {
                Ok(v) => respond_json(&mut sock, 200, &json!({"ok": v})).await,
                Err(e) => respond_json(&mut sock, 200, &json!({"err": e})).await,
            }
        }
        ("GET", "/events/head") => {
            let last = sim.bus.events.lock().unwrap().0;
            respond_json(&mut sock, 200, &json!({"last": last})).await;
        }
        ("GET", "/events") => {
            let last: u64 = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("after="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let wake = sim.bus.wake.notified();
            let mut got = sim.bus.after(last);
            if got.is_empty() {
                let _ = tokio::time::timeout(LONG_POLL, wake).await;
                got = sim.bus.after(last);
            }
            respond_json(&mut sock, 200, &Value::Array(got)).await;
        }
        ("POST", "/stage") => match sim.set_stage(body["stage"].as_str().unwrap_or_default()) {
            Ok(v) => respond_json(&mut sock, 200, &v).await,
            Err(e) => respond_json(&mut sock, 400, &json!({"err": e})).await,
        },
        ("GET", "/report") => {
            let r = sim.report().await;
            respond_json(&mut sock, 200, &r).await;
        }
        ("GET", "/log") => {
            let text = crate::commands::log_text(&sim.st);
            respond(&mut sock, 200, "text/plain; charset=utf-8", text.as_bytes()).await;
        }
        ("GET", p) if p.starts_with("/img/") => {
            let res =
                crate::imgproto::serve(sim.st.clone(), "GET".into(), p[4..].to_string()).await;
            let ctype = res
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/octet-stream")
                .to_string();
            respond(&mut sock, res.status().as_u16(), &ctype, res.body()).await;
        }
        _ => respond_json(&mut sock, 404, &json!({"err": "no such route"})).await,
    }
}

/// Builds the whole simulated app and returns it with the poll loop
/// running on the first stage (`1-menus`).
async fn start(data_dir: PathBuf, assets: AssetCache, shift_clock: bool) -> Arc<Sim> {
    let stages: Vec<Bundle> = STAGES.into_iter().map(Bundle::load).collect();
    let names = known_names(&stages);
    let replay = Arc::new(Mutex::new(Replay {
        stages,
        current: 0,
        asks: Vec::new(),
        names,
    }));

    if shift_clock {
        let at = &replay.lock().unwrap().stages[0].captured_at;
        let at_ms = chrono::DateTime::parse_from_rfc3339(at)
            .expect("capturedAtUtc")
            .timestamp_millis();
        SIM_CLOCK_SHIFT_MS.store(at_ms - crate::state::now_ms(), Ordering::Relaxed);
    }

    // The Riot client: the harness's base routes (the token), then every
    // captured answer in front of them, as in `replay`.
    let riot = MockServer::start().await;
    mock_riot(&riot).await;
    let served = replay.clone();
    Mock::given(path_regex(
        r"^/(chat|content-service|personalization|store|parties|pregame|core-game|mmr|match-history|match-details|name-service)/",
    ))
    .respond_with(move |req: &Request| served.lock().unwrap().answer(req))
    .with_priority(1)
    .mount(&riot)
    .await;

    let bus = Arc::new(Bus::default());
    // The app, built by its own startup function (the DB as `build_state`
    // opens it).
    let db_dir = data_dir.join("data");
    std::fs::create_dir_all(&db_dir).unwrap();
    let repo = Repo::new(open_db(&db_dir.join("opd1.sqlite")).expect("the DB"));
    let st = crate::build_state_with(Box::new(BusSink(bus.clone())), repo, assets, &data_dir)
        .expect("the app state");

    // Startup's background work (lib.rs `setup`): the asset tables, then
    // the clock-only My Stats tick.
    let tables = st.clone();
    tokio::spawn(async move {
        if tables.ensure_tables(false).await.is_ok() {
            tables.publish();
            crate::my_stats::notify(&tables);
        }
    });
    crate::my_stats::start_periodic(&st);

    // The Riot client's lockfile and log, and a session on them at the
    // production request rate.
    let lad = data_dir.join("LocalAppData");
    std::fs::create_dir_all(&lad).unwrap();
    write_client_files(&lad, riot.address().port());
    let session = Arc::new(
        RiotSession::connect_with_overrides(
            &lad,
            ConnectOverrides {
                pd_base: Some(riot.uri()),
                glz_base: Some(riot.uri()),
                valorant_api_base: Some(riot.uri()),
                ..Default::default()
            },
        )
        .await
        .expect("connect to the simulated Riot client"),
    );

    // The poll loop's connected half, at its own pace (poll.rs `run`).
    let poll_st = st.clone();
    tokio::spawn(async move {
        let mut poller = Poller::new(poll_st);
        poller.on_connected(session.clone()).await;
        loop {
            match poller.connected_tick(&session).await {
                Ok(()) => poller.sleep_until_next().await,
                Err(e) => {
                    log::info!("sim: the poll loop would drop the session: {e:?}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    poller.on_connected(session.clone()).await;
                }
            }
        }
    });

    Arc::new(Sim {
        st,
        bus,
        replay,
        riot,
        ignored: Mutex::new(Vec::new()),
        shift_clock,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a server for the UI driver: run it alone (docs/simulation.md)"]
async fn sim_server() {
    crate::logbuf::init();
    let port: u16 = std::env::var("OPD1_SIM_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(4517);
    let cache = std::env::var("OPD1_SIM_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("target")
                .join("sim-cache")
        });
    let data = tempfile::tempdir().unwrap();
    let sim = start(
        data.path().to_path_buf(),
        AssetCache::new(cache.join("assets")),
        true,
    )
    .await;

    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("the bridge port is free");
    println!("SIM READY http://127.0.0.1:{port}");
    serve(sim, listener).await;
}

/// The bridge's accept loop.
async fn serve(sim: Arc<Sim>, listener: TcpListener) {
    loop {
        let Ok((sock, _)) = listener.accept().await else {
            continue;
        };
        tokio::spawn(serve_one(sim.clone(), sock));
    }
}

/// One plain HTTP/1.1 exchange with the bridge (the test's client): the
/// status and the body.
async fn http(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut sock = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    sock.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    sock.read_to_end(&mut out).await.unwrap();
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, body.to_string())
}

/// The simulator itself, end to end without a browser: it starts, the
/// bridge answers over HTTP (invoke, events, stage, report), and the four
/// stages reach the screens they reach in `replay` (Lobby, Lobby, In Game
/// with 10 cards, Agent Select with 5).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sim_walks_every_stage_through_the_bridge() {
    let data = tempfile::tempdir().unwrap();
    // No valorant-api here: an unreachable base keeps the test offline.
    let assets = AssetCache::with_base(data.path().join("assets"), "http://127.0.0.1:9".into());
    let sim = start(data.path().to_path_buf(), assets, false).await;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(serve(sim.clone(), listener));

    let invoke = |cmd: &'static str, args: Value| async move {
        let (status, body) = http(
            port,
            "POST",
            "/invoke",
            &json!({"cmd": cmd, "args": args}).to_string(),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let wait_for = |want: &'static str, cards: usize| async move {
        let start = std::time::Instant::now();
        loop {
            let live = invoke("live_state", Value::Null).await["ok"].clone();
            if live["stage"] == want && live["players"].as_array().map_or(0, Vec::len) == cards {
                return live;
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "never reached {want} with {cards} cards: {live}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let stage = |s: &'static str| async move {
        http(port, "POST", "/stage", &json!({"stage": s}).to_string()).await
    };

    assert_eq!(http(port, "GET", "/health", "").await.0, 200);
    let (_, head) = http(port, "GET", "/events/head", "").await;
    let head: u64 = serde_json::from_str::<Value>(&head).unwrap()["last"]
        .as_u64()
        .unwrap();
    wait_for("menus", 1).await;
    assert_eq!(stage("2-deathmatch").await.0, 200);
    assert_eq!(stage("3-competitive").await.0, 200);
    let ingame = wait_for("ingame", 10).await;
    // The UI's event feed: every `live` push since the page "opened".
    let (_, events) = http(port, "GET", &format!("/events?after={head}"), "").await;
    let events: Vec<Value> = serde_json::from_str(&events).unwrap();
    assert!(events.iter().any(|e| e["event"] == "live"), "{events:?}");
    let me = ingame["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["isSelf"] == true)
        .expect("the self card")
        .clone();
    assert_eq!(stage("4-agentselect").await.0, 200);
    wait_for("pregame", 5).await;

    let puuid = me["puuid"].as_str().unwrap();
    let details = invoke("player_details", json!({"puuid": puuid, "sync": false})).await;
    assert_eq!(details["ok"]["card"]["puuid"], puuid, "{details}");
    assert!(invoke("no_such_command", Value::Null).await["err"].is_string());
    assert_eq!(stage("5-nothing").await.0, 400);
    let (_, report) = http(port, "GET", "/report", "").await;
    let report: Value = serde_json::from_str(&report).unwrap();
    assert!(!report["riotCalls"].as_array().unwrap().is_empty());
    assert_eq!(report["nameLeaks"], json!([]), "R150");
    assert_eq!(report["stage"], "4-agentselect");
}
