# OPD1 TRCKER

A lightweight Windows desktop tracker for VALORANT that reads the **local Riot client API** (same approach as kryotrades/Valorant-Scout) and shows live Lobby / Agent Select / In Game player cards plus the user's own deep competitive stats.

The name is spelled `OPD1 TRCKER` on purpose. Never "correct" it to TRACKER.

- User-facing spec, in Arabic, the source of truth: `docs/requirements-raw.md`
- Reference screenshots (content only, never copy their styling): `docs/refs/`
- Asset lookup table: `docs/refs/valorant-api-assets.md`
- Historical implementation plan (not a current task list): `docs/plan.md`
- Current session status and known failures: `docs/handoff.md`
- Available visual references: current `ui/src/` Svelte/CSS and `ui/tests/baselines/compact/` (R211). The original external design handoff is not part of a fresh checkout and is no longer a required dependency (user, 2026-10-29). The approved compact prototype is the current shell (R205, user 2026-11-03; see `docs/compact-design.md`); the v2 sections of `docs/design-spec.md` and the root-level v2 PNGs in `ui/tests/baselines/` are historical references, not goldens to restore or regenerate. Ask for a new reference only when the requested visual change actually needs one.
- Precedence: newer dated user decisions in `docs/requirements-raw.md` beat older rules. Read the relevant ruling in `docs/DECISIONS.md`; historical plans do not override current instructions. Keep these rules updated when a decision changes.
- Build spec: `docs/compact-design.md` (R205) for the current shell; the v2 sections of `docs/design-spec.md` and the existing regression baselines are historical, not approved goldens. Older v8 sections describe history, not instructions to restore the old UI. Preserve Hidden names, Smart data and Hard limits when changing visuals.

### Decision log
| ID | Date | Status | Core ruling |
|---|---|---|---|
| R205 | 2026-11-03 | active | Compact redesign prototype integration, 700×860 default / 680×760 min, Glance 420×420 |
| R206 | 2026-11-04 | active | Remove pin/always-on-top entirely; label Peak and point current-gap downward |
| R207 | 2026-11-04 | superseded | Peak act-age subtitle; restored party brackets; initial metric color tables |
| R208 | 2026-11-04 | active | Correct party reference: rounded vertical spine with small arrows into portraits |
| R209 | 2026-11-04 | superseded (partial) | Solid party strokes; wider white thresholds; compact profile section order |
| R210 | 2026-11-04 | active | Exact 6 metric colors & 5 continuous threshold arrays; Profile single vertical scroll (no 340px cap/scroll in RecentTable); measured layout in ProfileDrawer (no grid gaps, exact 12–20px Mates-to-Maps gap, deterministic left/right placement); unified .mlabel headings; review NSIS installer authorized (no auto-install; merging now follows R226) |
| R211 | 2026-11-04 | active | User approved the full Compact design; migrate active visual references to baselines/compact at both normal sizes and square Glance, retaining v2 history and unchanged quality gates; Windows remains the app target |
| R212 | 2026-11-04 | active | Fixed window: exactly 700×860 normal and 420×420 Glance, not resizable or maximizable; Maximize button removed (supersedes R205's 680×760 minimum and resizable/maximizable) |
| R213 | 2026-11-04 | active | ASCII fits by its real laid-out width (hidden twin, bisected font size, 8px floor) |
| R214 | 2026-12-03 | active | The GitHub repo is public; nothing secret, no real logs or personal paths |
| R215 | 2026-12-03 | active | Anonymized real captures under `src-tauri/testdata/captures/` replayed by `pipeline_tests::replay` |
| R216 | 2026-11-06 | active | Profile opened from Live/Glance asks Riot nothing until its `Request more information` (one deduped Rust queue, states survive close, reset on account/new match); built 2026-12-08 |
| R217 | 2026-12-03 | active | Compact is the app's design on main (replaces v2), with its fixes and tests |
| R218 | 2026-12-07 | active | Party fix: same `partyId` in any shared match of the last two confirms (any team, custom/warm-up); history details fetched first; spine runs through rows between members, overlapping groups in separate lanes |
| R219 | 2026-12-08 | active | Lightness pass: pages other than Live and the profile drawer load on first open; WebView2 low memory target while hidden; 520px `mapThumb` for small map boxes |
| R220 | 2026-12-08 | active | Security update: rusqlite 0.41 (SQLite 3.54.1), cookie, url, rustix, tokio, serde_json; old-SQLite DB fixtures prove the upgrade |
| R221 | 2026-12-11 | active | Native message when startup or the DB open fails; off-screen profile of a once-hidden player shows the known name plainly between matches; Live/Glance `Hidden Player` + tip `Hidden name` |
| R222 | 2026-12-15 | active | Profile from Live: last 5, K/D/HS% hidden under a lock with `Show last 20 matches stats` (current act's 20); reset on match end or dodge; party last 5; own page act-20 without sync; Avg ACS removed |
| R223 | 2026-12-15 | active | Review suggestions 2, 3, 4, 7, 8 cancelled for good |
| R224 | 2026-12-15 | active | Live-match simulator: the whole app on the real captures (real backend + release UI as WebView2, clocks at capture time), `npm --prefix ui run sim`, in CI with screenshots |
| R225 | 2026-12-17 | active | Net RR = how far the rank moved (RR after the newest update less RR before the oldest), not the sum of Riot's per-match changes: Comp act card, session, History day pill |
| R226 | 2026-12-17 | active | Changes to what the tracker can know or to its design/look go to the user first with screenshots; every other fix merges by itself once simulator, tests, CI and rules review pass |
| R227 | 2026-12-21 | active | Another player's Recent matches open a small window over the profile laid out like the Live match: Live rows with party spines from the match's partyId, K · D · A only, profile owner marked; own matches and other entry points keep the full scoreboard |
| R228 | 2026-12-21 | active | Rules follow the app: Last 5 = streak arrow + tooltip, party tooltip `Queued together` / `Probably queued together` + names, Peak `V26 A4 · 1mo ago`; the encounters tooltip changes to the rule `1 with · 0 against` |
| R229 | 2026-12-23 | active | How Claude works (section below): tests for the change once and the full list once at the end, risky areas without a limit; measuring only for lightness work; reviewers' findings checked, not obeyed; short progress updates; marked-up pictures; two self-review rounds on screens. R226's merge rule is now also in the `ship` skill and the project text |


## Working with the user

- The user doesn't code. Talk to them in Arabic (Gulf dialect is fine), short and plain, no jargon walls. Use a diagram when a picture explains better.
- Before asking the user to test a change in a real match, run the live-match simulator (`npm --prefix ui run sim`, R224, `docs/simulation.md`) and look at its screenshots; it replays the user's real captured evening through the whole app.
- The user tests on their Windows PC with VALORANT. Claude works on a Linux VPS with no game client. Anything touching the real Riot client is verified by the user. Ask for their result or the in-app "copy log" output (Ctrl+Shift+L). Ctrl+Shift+D writes the redacted raw answers to a folder, now with `log.txt` and the error bodies (`<endpoint>.error.json`) of failed calls (R158).
- Use available tools and skills when helpful; no specific plugin or skill is required to open or maintain this project.
- Update `docs/handoff.md` directly before context gets long and at session end. Record the commit, work done, verification, known failures and next task. Keep `docs/requirements-raw.md` updated with new user decisions.
- Resolve routine typography and spacing from the existing compact tokens and components. Ask the user only about product choices or visual changes that need a decision.
- Every step is committed with a clear conventional message and pushed to the GitHub repo right away (2026-09-29). Commit explicit paths only (`git commit -m "…" -- <paths>`); never commit temporary design exports or root `*.zip`.
- Repo files: README.md, CHANGELOG.md (Keep a Changelog; the release section is filled at release from `git log`), docs/ARCHITECTURE.md, docs/DECISIONS.md, docs/design-spec.md, AGENTS.md, LICENSE (proprietary), THIRD-PARTY-NOTICES.md, .editorconfig, .gitattributes, docs/claude-project.md (the claude.ai project's goal and instructions), `.claude/skills/ship` (checks, CI, installer, merge, report), `.claude/skills/deep-review` (multi-agent review before a big merge), `.claude/agents/rules-reviewer.md` (quick rules check before a PR).

## How to work (R229, user 2026-12-23)

- **Tests:** while working, run the tests for what you changed, once. Run the full list (the `ship` skill's, simulator included) once at the end. Run a passed test again only if the code it covers changed since. After a late fix, run what the fix touches; CI runs everything again on the exact commit.
- **No limit on risky work:** database migrations, hidden names, Riot requests and tokens, and bugs that are hard to reproduce. Check those as much as they need.
- **Measuring** is for lightness work (RAM, CPU, bundle size, requests), or when the user asks. Measure first, fix the biggest cause, keep the change only if the number is clearly better and the tests pass, and report before and after.
- **Reviewers and other agents:** think for yourself. A finding or an objection is a claim to check, not an order: check it against the code and these rules, then fix it, or drop it with proof from the code and say so in the report. A wrong objection does not stop the work. One kind is never yours to drop: that the change needs the user's yes (R226). It waits for their answer.
- **Updates:** before starting, tell the user the plan in a sentence or two. While working, one short line when a major part starts, the plan changes or something slow launches. At the end, say what is still weak and what you could not check (such as anything that needs the real Riot client).
- **Pictures from the user:** what is not marked stays as it is. Say so when something in the picture does not match the app or these rules.

## Stack (decided, don't revisit without the user)

- **Tauri 2** shell, using the system WebView2.
- **Rust core:** all Riot + valorant-api HTTP, polling, caching, and the SQLite DB.
- **Svelte 5 + Vite** SPA (no SSR, no SvelteKit server). Plain CSS custom properties for tokens. Tailwind v4 allowed. No runtime CSS-in-JS.
- **No Python, no Electron, no React, no Framer Motion.** Use Svelte transitions + CSS for motion.
- **Rust → UI data flow:** Tauri events (push). The UI never polls Riot.
- **SQLite** (`rusqlite`, bundled), stored in the app data dir.
- Lightness is priority #1 and the tie-breaker for every decision (RAM, CPU, bundle size, request count). Elegant design is #2.

## Build and distribution

- **GitHub:** the repo is public (R214, user 2026-12-03, supersedes "private repo only"). Never commit secrets, tokens, real logs or personal match data. The one exception is the anonymized capture bundles under `src-tauri/testdata/captures/` (R215): every puuid, match and party id replaced, two letters added to every name. No auto-updater.
- **GitHub Actions** (`windows-latest`) builds the NSIS `Setup.exe` as a workflow artifact. The user downloads it and sends it to friends manually.
- **The installer must remove the previous version's program files, settings, and image cache.** It must NOT delete the SQLite DB. DB schema changes go through versioned, automatic migrations (`PRAGMA user_version`).
- DB schema: every change is a new versioned migration appended to `MIGRATIONS` (`PRAGMA user_version`); existing migrations are frozen, migration 1 included (R89, 2026-09-29). No self-heal code, no in-place edits.
- The uninstaller's optional "Delete app data" checkbox (off by default) removes everything, the DB included — accepted as the user's explicit choice (2026-09-29). A normal reinstall never touches the DB.
- **Unsigned build.** Friends click through SmartScreen "More info → Run anyway". That's accepted.

## Window

- (R190; compact geometry R205; pin removal R206, user 2026-11-04) No native frame: the app's own title bar has Minimize and Close (no Maximize: the window is fixed-size, R212), with no pin, connection/status pill or own-rank control. **Always-on-top is removed entirely**, including Glance and settings. **Fixed 700×860** (R212, user 2026-11-04): not resizable, not maximizable, no fullscreen. Glance mode shrinks it to a **420×420** square and returns to exactly 700×860 at the same position on exit without forcing it over other windows.
- (R193) Close goes to the tray when Settings' "Close to tray" is on (default), otherwise it quits. "Launch with Windows" (default on) starts minimized in the tray. "Saved player in my match" sends a Windows notification. (R205: Settings' UI is postponed, so those toggles are not shown yet; the stored defaults above still apply.)

## Screens

**Nav rail (R189; compact grouping R205, user 2026-11-03):** Live · Records (History, Saved players, Competitive) · Tools (Skins, ASCII) · Settings · About. Records and Tools are disclosures that open on click and close on Escape, returning focus to their trigger; Settings is intentionally empty (page title only) for now. The profile drawer and History scoreboard replace the old standalone Details/My Stats pages.

- Live includes waiting/last-match state, party/lobby, Agent Select and In Game views, connection/error states and the post-match recap.
- Agent Select brings the user to Live; the recap remains until the next queue. Do not restore the old rule that immediately returned to Lobby with no recap.
- The profile drawer opens from player rows; matches open the scoreboard with a return path to their source.
- Saved players and private notes, History, Competitive stats, Skins, ASCII, Settings (kept reachable but intentionally empty for now) and About are implemented already.
- For precise layouts and stage behavior read the current screen components, tests and `docs/compact-design.md`. No scrolling in normal Live views; profile and list pages may scroll.

**Player card fields:**
- Player Card image
- Riot ID with the Tag visually distinct
- Long names: only the name part truncates with `…`; the tag is never cut; the ⟲ badge has a fixed reserved slot; hovering a truncated name shows the full `Name#TAG` (tooltip only when truncated).
- Account Level
- Current Rank: icon + tier name + exact RR. When Riot's MMR request gives no answer, the rank comes from the player's stored competitive updates (exact RR) then from the tier the pregame / party answer carries for the player (RR shows `—`, shown at once, R161), or, failing that, from the tier of a stored current-act match (RR shows `—`) (R154, user 2026-09-30).
- Previous Act Rank: icon + tier name (`—` if none)
- Peak Rank: icon + tier name + the act it was reached in (`V26 A4 · 1mo ago`, `E9 A3 · 1y ago`, R207/R228); time is since that act ended, not the day the peak was hit. Current act → `This act`. Hover shows the full act name and dates (the design's tooltip shows dates only — add the act name). If the peak tier was reached in several acts, show the most recent (R7).
- K/D and HS% from the last 5 Competitive matches
- Current-act Win Rate
- Last 5 Competitive results (R228): no W / L / D squares on the row. A streak arrow beside Win% (`↑2` won, `↓3` lost) shows from 2 same results in a row (a draw ends it); its tooltip says `Won/Lost the last N matches` and lists the last 5, oldest first.
- Agent **head icon** (`displayIcon`) only after the agent is locked (hovering doesn't count — R99). Never show a placeholder agent.

**Card indicators** (one meaning, one look, each explained by a tooltip; no visible legend):
- Outline around the card = the user's own card.
- (R222, user's choice A) 3px red left edge + light red tint = the user's own row and their own party members' rows (Glance: the own-row tint and red border on the same rows).
- Solid left party spine with small arrows into the portraits + party-coloured portrait frame = detected party (R208, R209: solid for likely and confirmed alike). Tooltip `Queued together` (confirmed) / `Probably queued together` (likely), then the group's names (R228).
- ⟲ + count = past competitive matches with the user (see Encounters).
- Eye-off icon + dotted-underlined name + tag = hidden player's name remembered by the DB, from any source (R145). The tooltip names the source: `Hidden name · known from your match` or `Hidden name · known from a past match`, each + map · date; `Hidden name · seen before` + date only.
- Eye-off icon + italic agent name = hidden name. Tooltip `Hidden name`.

**Player profile data** (shown in the profile drawer; scrolling allowed; retain these data scopes, not the old standalone page layout):
- Close returns to the underlying screen; scoreboard Back returns to its source.
- **Recent Competitive Matches:** 3 shown, each with map image and result. **Show More** reveals more, up to 8 total, newest first. No count picker.
- **Top 3 Teammates** for the current act, with full names and shared match count. Computed from the last 20 current-act comp matches plus any older matches already in the DB.
- **Loadout:** Vandal, Phantom, Operator, and Sheriff skins, in the equipped chroma. The user's own loadout comes from personalization v3 (`/personalization/v3/players/{puuid}/playerloadout`; v2 returns 404 on every shard, R148).
- Encounter history with the user (see Smart data).
- Hero stats: Win%, Games, W / L for the current act; K/D and HS% from the last ≤20 current-act competitive matches (tooltip `Last N competitive · this act`) (R116, user 2026-09-29); locked from Live until requested (R222).
- (R216, R222) A profile opened from Live (Glance included) of another player outside the user's party is built from their **last 5** stored competitive matches (Recent, Top teammates, Map performance) and shows **no K/D or HS%**: those sit blurred under a lock with `Show last 20 matches stats`. Pressing it runs the R216 request (one queue in Rust, one request per player, backoff after a failure: competitive updates, up to 20 match-details, the rank refresh) and the page switches to the current act's last 20. The unlock lasts until the match with that player ends or Agent Select is dodged (a new match or an account change clears it too). Party members: always last 5, no lock, no request. The user's own page shows the act's last 20 and never syncs on open (live sync + backfill keep it). Opens from any other screen sync by themselves. Average ACS is not in the profile (R222).
- Clicking a recent match or an encounter row opens **Match Details** (the design's scoreboard: ACS, K/D/A, +/−, ADR, HS%, half scores, rank per player). Hidden-name rules apply inside it (see Hidden names). (R227) A recent match of **another** player opens instead a small window over the profile, laid out like the Live match: map box, result and score; per team Live's strip and rows (party spine and frames from that match's `partyId`, portrait, name, agent, rank) with only K, D and A; the profile's owner marked (lighter row, name and portrait box in the owner violet, corner brackets around the box); players also in the user's current live match get their name coloured; the user's own row with Live's own-row look. Close/Escape returns to the profile.

**Competitive data** (the Comp screen, formerly My Stats; scrolling allowed; period is the current act):
1. Rank card: tier, RR, W–L, RR to next tier, net RR, average win/loss RR, recent rank changes
2. RR progression chart
3. Session: net RR and W/L streak. A new session starts after a 6h gap with no comp match
4. Last 5 comp matches: map, result + score, agent, K/D/A, K/D, ACS, HS%, RR change
5. Maps table
6. Agents table
7. Win rate by weekday and by time of day
8. Auto insights (best/worst map, time of day, weekday vs weekend, RR economy, last 7 days)

Match History, Settings (empty for now), Saved players with notes, Skins, ASCII and About are built in the compact shell (R189, R205, R217).

## Design rules

- English UI only. Dark, calm, low-glare palette with one red accent (`#d63743` on a lifted near-black canvas; R205). No bright white surfaces, and body text is off-white.
- (R207–R210, 2026-11-04) Live/profile K/D, HS and Win rate use the six colors (0: `#D32F2F`, 1: `#FF5252`, 2: `#FF9100`, 3: `#FFFFFF`, 4: `#69E08A`, 5: `#00C853`) and **R210 continuous lower-bound thresholds** in the latest requirements block (5-match Live KD `[0.72, 0.79, 0.87, 1.15, 1.39]` & HS `[0.15, 0.175, 0.205, 0.275, 0.33]`; 20-current-act-match profile KD `[0.81, 0.86, 0.92, 1.10, 1.24]` & HS `[0.16, 0.185, 0.21, 0.27, 0.32]`; full-act WR `[0.36, 0.40, 0.44, 0.56, 0.64]`). Raw values determine band; value 0 maps to color 0 (`#D32F2F`); KD > 1 unbounded; negative/invalid maps to neutral. Peak shows its name and act-age subtitle instead of division cells. Party connectors follow the user's supplied R208 image: rounded spine with small arrows into portraits, independent group colors, no stray boxes. **R209 makes all Live connectors/portrait frames solid**, likely or confirmed; confidence remains in data/tooltips. R208 corrects the assistant's mistaken R207 no-arrow interpretation; do not redesign beyond this reference.
- (R209, R210) Profile sections after rank/stats prioritize Encounters when present, then Top teammates; with no encounters, Top teammates is first. Encounters and Recent matches are compact half-width panels like Top teammates/Map performance, not full-width strips. **R210 eliminates internal Recent matches scrolling and 340px height cap** in favor of a single profile vertical scroll flow while removing grid spacing gaps below Top teammates, unifying section headings (`.mlabel`), and keeping all six recent matches in normal flow. Preserve scoreboard/privacy rules.
- Follow the compact design's type scale exactly (Barlow Semi Condensed 500/600/700 unifies names, captions and tabular metrics; Geist Mono stays for code and micro-labels; body text stays ≥12px; tabular numerals for stats; R189, R205). Never shrink fonts to fit. Sizes follow the design.
- **No text may overlap or crowd numbers.** Every label/value pair gets its own space and a consistent alignment.
- **No status text or badges** beyond what the design shows (R191: the lost banner, the error and waiting screens, the queue timer; a status dot remains only in Glance). The title bar no longer carries the connection pill (R205). No "BETA", "Saved data", "refresh unavailable".
- Loading uses neutral skeleton shapes with no text. Missing values show `—`.
- Put extra detail behind hover tooltips instead of adding visible text.
- Stat scope is not printed on screen (no "Last 5 comp" / "This Act" headings). Each stat's tooltip names its scope: K/D and HS% → "Last 5 competitive"; Win% → "This act · W · L · games"; last 5 → the streak arrow's tooltip. The Peak label `This act` stays.
- The `docs/refs/` screenshots are the *content* reference only. The user dislikes their fonts and number/label arrangement.
- **Verify every screen before showing the user.** Render it at 700×860, 680×760 and (Live) Glance 420×420 in a headless browser, screenshot it, and check for overlap, clipping, and unwanted scrollbars. Then look at it as a picky user would and fix what looks worst, two rounds at most, before showing it (R229).
- Fonts are bundled locally (latin-subset woff2, only weights used). No runtime requests to Google Fonts or any CDN; images go through the Rust img cache (CSP stays strict).
- The compact design has one theme (red accent `#d63743`, Barlow Semi Condensed 500/600/700 with Geist Mono for code); the v2 violet accent and the v8 options are gone (R189, R205).
- **R211 visual acceptance:** The user explicitly approved the whole new Compact design after choosing it over the historical v2 comparison. Active snapshots live under `ui/tests/baselines/compact/` at 700×860, 680×760 and (Glance) 420×420, rendered in the pinned CI image. Root-level v2 snapshots are history, not current acceptance targets. Keep comparison tolerance and functional/privacy tests intact; missing required Compact snapshots fail rather than skip. Windows builds/tests remain mandatory even when other checks run on Linux.

## Hidden names (incognito)

- If a player's identity is hidden, hide **only** the Riot ID + Tag. Every other field stays visible.
- Until the player locks an agent (only possible in Agent Select): `Hidden Player` in the hidden-name style, empty agent slot (never a placeholder agent). Tooltip `Hidden name` everywhere, Live and Glance included (R221).
- Once the player locks an agent (hovering doesn't count — R99, user 2026-09-29): the agent name, no tag.
- The user's own card always shows the user's own name (from the local chat session, never name-service) (R43/R49).
- These rules apply everywhere a live player appears, including Player Details (Top 3 Teammates, encounter rows) and Match Details (R18).
- Account level shows `—` only when Riot itself withholds it (HideAccountLevel) — a separate player setting, not part of the hidden name — except on the user's own card, which always shows the user's own level (R100).
- **Exception:** if the DB already knows that player's name, show it during live stages in the remembered-name style (Card indicators). Which sources count is in the R145 paragraph below.
- **Never request a hidden player's name** from any endpoint (name-service or otherwise) while that player is incognito in a live stage (R150 below).
- **Names from any source (R145, user 2026-09-30) and name-service (R150):** During live stages, a hidden player's name shows in the remembered style when the DB knows it from any source: the user's own matches, other matches, or a name-service answer from when the player was visible. The tooltip names the source. Outside live stages, name-service may be asked for match participants with no known name. Riot blanks anyone who currently hides their name. A live-incognito player's **name** is never requested (name-service is never called for them during a live stage); their rank, stats and history are fetched like anyone's ("every other field stays visible").
- After a match ends, show names as the client/match-details shows them. The game's own Match History shows every player's real name after the match, so the app asks name-service once for that match's other players, including the ones hidden during it (R151–R153, user 2026-09-30), stores the names by PUUID, and shows them later in the remembered style. (R221) Between matches, the profile header of a player seen hidden who is now off the live screen shows the best known name plainly, as History does; while a match runs it keeps the remembered style. Player Details / Match Details ask for the names they lack. Asks are only sent between matches: nothing is asked while the stage is Agent Select or In Game (a Deathmatch counts as a match too).
- Match Details: in every view, a player incognito on the live screen now shows as on their card: the remembered name when the DB knows it from any source (R145), else the agent name (R93). Otherwise, a match the user played shows names as match-details gives them, and so does a match the user did not play when Riot returns them (R143); a player with no stored name shows as the agent name (or the remembered name). A row Riot left blank shows the name stored in the players table, else the agent name (R145 supersedes R74's rule that only the user's own matches supply known names; match-details has no incognito flag).

## Smart data (SQLite)

- **Players are keyed by PUUID**, so they're recognized even after a name change.
- **Cross-account memory (2026-10-30, R198):** names learned locally are shared across Riot accounts on the installation — `players`/`match_players` are keyed by PUUID and `known_name` reads every stored match/name row (source `ownMatch`, `otherMatch` or `seen`). Account-scoped data follows the current Riot account: the match-history index, My Stats/Competitive stats, encounters, the owned-skins collection and saved/derived account state; saved-player notes and the shared name memory stay keyed by PUUID. A live-incognito player's name is still never requested.
- **Match details are immutable:** fetch once, store forever, never refetch. Store extracted compact rows (~1–2KB per match), not raw JSON.
- **Sync, don't refetch:** for a known player, fetch the history list (one cheap call), diff it against stored match IDs, and fetch only the new matches. No new comp match means rank is unchanged, so skip the MMR call.
- **Own history backfill (R101, user 2026-09-29):** on connect and after each match, page the user's own match history (all queues) back to the last match a finished backfill confirmed, and fetch match-details only for unknown ids. Throttled, lowest priority, behind live cards. The first run stops at the current act start or 200 matches (Claude's lightness bound, not the user's).
- **Assets** (valorant-api JSON + images) are cached on disk after first download.
- **Retention:** keep everything. The DB is the app's memory and survives reinstalls.

**Party detection** (automatic, both teams, Agent Select + In Game):
- Look at each player's last 2 matches in **any mode, including Deathmatch**.
- Two players whose **most recent** match is the same match on the same team are a **likely party**. In Deathmatch there are no teams, so "same match" is enough.
- They're a **confirmed party** if both of their last 2 matches are shared, **or** if match-details gives both the same `partyId` in **any** match the two share among their last 2, whatever teams that match put them on (R218: a 1v1 custom game puts a duo on opposite sides; a solo warm-up Deathmatch can sit between the shared game and now). With a matching `partyId`, one shared game is enough.
- (R218) The matches phase downloads the history's two matches before the five competitive ones, so the party evidence arrives first.
- Link transitively: A–B plus B–C means A–B–C.
- Display is a per-group colour spine with arrows into the portraits (R208), solid whether likely or confirmed (R209); confidence lives in the tooltip. No text. Rows keep Riot's order (R53), so a group's spine runs from its first to its last member through the rows between; groups whose spans overlap get separate lanes, the longer one 5px further left (R218).
- The user's own party comes directly from the client.
- Players on opposite teams in the current match are never linked.
- Marks come only from history synced in this session; a party spine may appear a few seconds after the card.
- Each group has its own colour across the screen. The design has 2 party colours; extend to 4 per accent (max real groups: 2 ally + 2 enemy, since the user's own party is excluded), distinct from W/L colours and the accent.

**Encounters:**
- Count every past **competitive** match shared with the user, with or against (user 2026-09-30, R156). Deathmatch and other queues do not count; party detection still uses any mode.
- The card shows ⟲ + count only when the count is above 0. Hover: `N with · M against` (e.g. `1 with · 0 against`, plain text, Live and Glance; R228).
- Player Details lists shared matches as the design shows them (map, date, side, both players' agent + rank), with the result from the user's side under the header `Your result`. Clicking a row opens Match Details.
- **The user and their own party members get no party spine and no encounter badge.**

## Riot local API essentials

- **Lockfile:** `%LOCALAPPDATA%\Riot Games\Riot Client\Config\lockfile`, format `name:pid:port:password:protocol`. Local calls use `https://127.0.0.1:{port}` with Basic auth `riot:{password}` and a self-signed cert.
- **Tokens:** `/entitlements/v1/token` gives the access token + entitlements JWT. Re-fetched before a call when the cached one is over 50 minutes old, and once per call on 401, 403 or 400 `BAD_CLAIMS` (R166). Riot answers decode tolerantly: a missing or `null` non-identity field never fails a whole answer, and a roster entry whose hidden flag is missing counts as hidden (R166).
- **Remote headers:**
  - `Authorization: Bearer`
  - `X-Riot-Entitlements-JWT`
  - `X-Riot-ClientPlatform`
  - `X-Riot-ClientVersion`
  - `User-Agent` (Scout's value, `ShooterGame/13 Windows/10.0.19043.1.256.64bit`; remote calls only) (R159)
- **Client version:** from the game's own presence first (`partyClientVersion`), then valorant-api, then `ShooterGame.log`, then `release-09.00`, in Scout's order (R159, supersedes R17). Never `/product-session/v1/external-sessions`. Its source is logged once.
- **Region/shard:** parse the `pd.` and `glz-` URLs from `%LOCALAPPDATA%\VALORANT\Saved\Logs\ShooterGame.log`.
- **Stage:** comes from the `/chat/v4/presences` private blob (`sessionLoopState`), confirmed by the `pregame/v1/players/{puuid}` and `core-game/v1/players/{puuid}` endpoints.
- **Endpoints:**
  - `pregame`, `core-game` (+ loadouts; the user's own loadout via `personalization/v3`)
  - `mmr/v1/players/{puuid}` (+ `/competitiveupdates`)
  - `match-history`, `match-details`
  - `name-service/v2/players` (never for a hidden player during a live stage; after the match every participant without a stored name is asked once)
  - `parties`
  - `content-service/v3/content` on `shared.{shard}.a.pvp.net` (the current act: `IsActive` act, previous = `EndTime == StartTime`; valorant-api dates only as the fallback, R162)
- **Throttle** every remote call with a token bucket and honor `429 Retry-After` in full (sanity ceiling 120 s, R160). Holds are per family, `mmr` (`/mmr/` paths) and `other`; a call during a hold (an `other` one when more than 10 s is left) returns at once and never blocks the worker. Reference implementation: Scout's `backend/riot_client.py`.

## Hard limits

- No instalock, no agent-select automation, no dodge, no writes to the Riot client beyond what reading requires.
- **Demo/fake-data mode is a temporary dev tool only.** It covers Lobby / Queue / Agent Select / In Game, lives behind a dev-only flag, `import.meta.env.DEV` only (no Rust feature, R40), must not affect layout, and is compiled out of release builds. Never design around it.
