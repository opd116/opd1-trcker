# Offline Riot Simulation (design)

OPD1 TRCKER already runs its backend logic against mocked Riot services in
`src-tauri/src/pipeline_tests/` and `crates/riot/tests/`. This document names
the scenarios a developer can run without launching VALORANT, and the boundary
between what they prove and what still needs a real client.

## Running

Rust backend scenarios (offline, no network):

```bash
cargo test -p opd1-core -p opd1-riot -p opd1-trcker
```

Named filters:

- `cargo test -p opd1-trcker -- simulation` — the full offline match
  lifecycle (`pipeline_tests::simulation`): Disconnected → Lobby → Agent
  Select → In Game → Match End → Lobby with ten players, hidden names and
  SQLite persistence.
- `cargo test -p opd1-trcker collection` — skins collection path.
- `cargo test -p opd1-trcker names` — hidden-name memory.
- `cargo test -p opd1-trcker account` — account switch.
- `cargo test -p opd1-riot endpoints` — endpoint decoding.
- `cargo test -p opd1-riot --test tolerant_decoding` — tolerant decoding
  (`crates/riot/tests/tolerant_decoding.rs`).

UI checks:

```bash
npm --prefix ui run test
npm --prefix ui run check
npm --prefix ui run build
```

Playwright (requires the UI dev server):

```bash
cd ui && npx playwright test
```

## Scenario coverage

- Full lifecycle (`lobby` → `agent-select` → `ingame` → `match-end`):
  `pipeline_tests::simulation`. Single-stage status checks:
  `pipeline_tests::status`.
- `account-switch`: `pipeline_tests::account` plus UI account-switch specs.
- `skins-full`, `skins-failure`: `v2::collection` tests.
- `hidden-player`: `pipeline_tests::names_fill` and `name_stability`.

## Replay of the user's real capture (R215)

`src-tauri/testdata/captures/2026-12-03/` holds four stages the user captured
on their PC with the OPD1 Capture tool: `1-menus`, `2-deathmatch`,
`3-competitive` (In Game) and `4-agentselect`. Each `.json.gz` is
`{"meta": …, "files": {"<name>.json": <Riot's answer>}}`. Before commit every
player puuid, match id, party id and Premier roster id was replaced with a
stand-in (the user's own puuid is the harness's `ME`) and two letters were
added to every Riot name; ranks, levels, stats and agents are as captured.
Friends' presences were dropped.

```bash
cargo test -p opd1-trcker replay -- --nocapture
```

`pipeline_tests::replay` serves those answers from the mock client and drives
the real poller through the four stages. It prints one line per card and
checks: stage, roster size, the user's own name and level on every stage,
no incognito name shown, nothing left loading, and R150 (no incognito puuid
sent to name-service). `OPD1_REPLAY_OUT=<dir>` also writes each stage's live
state (`<stage>.live.json`, the UI's wire format) for rendering in the UI.

What the capture does not hold, so the replay shows less than the real app
would: the party answer in Agent Select / In Game (the duo shows a ⟲ badge
instead of being the user's party), name-service answers for visible players
(their name shows `—`), and match-details beyond each player's last two
matches (K/D, HS% and last-5 use fewer matches). A future capture tool
version should save those calls too.

## Isolation

All tests use in-memory SQLite (`:memory:`) or temp dirs, wiremock servers,
and `RiotSession::connect_with_overrides`. No test contacts Riot production.
Missing mock endpoints fail the test rather than falling back.

## Opt-in capture procedure (read-only, user-controlled)

To capture real Riot responses for future fixtures, run the app with the
existing redacted dump (Ctrl+Shift+D) during a user-controlled live session.
The dump writes `log.txt` plus redacted JSON per endpoint under the app data
dir. Review the output for secrets before sharing; never commit tokens,
passwords, or raw personal match data. Convert sanitized bodies into
schema-faithful fixtures under `crates/riot/tests/fixtures/`.

## What remains unverified without VALORANT

- Real Riot entitlements response shape beyond captured fixtures.
- Real client-version and region parsing from `ShooterGame.log`.
- Live stage transitions timing.
- SmartScreen/installer behavior.
