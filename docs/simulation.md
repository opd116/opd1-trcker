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
