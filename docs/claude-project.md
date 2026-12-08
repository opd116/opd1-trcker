# Claude project setup (OPD1 TRCKER)

The texts the user pastes into the claude.ai Claude Code project for this repository. They are kept here so a later change is tracked like any other doc. When the project's rules change, update this file and paste the new text again.

- **Name:** `OPD1 TRCKER` (intentional spelling).
- **Context:** only `opd116/opd1-trcker`.
- **Environment:** `opd1-trcker`. It already has the setup script: WebKitGTK and the other Linux build packages, `npm ci`, rustfmt and clippy, `cargo fetch`.
- **Models:** keep the defaults (Coordinator and Threads on the newest Opus, threads at High). Keep "Continue threads automatically when usage limits reset" on.
- **Memory:**
  - Leave Auto memory to Claude.
  - No memory files are needed: the repository's `CLAUDE.md`, `AGENTS.md` and `docs/` hold the rules and the state.

Every thread loads the repository's `CLAUDE.md`, and the skills and agents under `.claude/`:

- the `ship` skill;
- the `deep-review` skill (`.claude/skills/deep-review/review.js`);
- the `rules-reviewer` agent.

## What do you want to work on?

```text
OPD1 TRCKER: a light Windows desktop tracker for VALORANT (Tauri 2 + Rust + Svelte 5) that reads the local Riot client and shows Lobby / Agent Select / In Game player cards plus my own competitive stats.

Goals, in order:
1. It works right in real matches: fix whatever I find when I test the newest installer on Windows.
2. It stays as light as possible (memory, CPU, size, Riot requests).
3. The approved Compact design stays polished; no redesign unless I ask.
4. New features only after I approve them.

State: everything up to R219, plus the "Request more information" profile button (R216), is on main. The newest installer comes from GitHub Actions. Settings stays empty until I decide what goes in it. docs/handoff.md has the details.
```

## Project instructions

```text
I own this project but I don't code. I test on my Windows PC with VALORANT. Talk to me in short, plain Gulf Arabic. Code, commits and docs stay in English.

Every thread, before changing anything:
- Read CLAUDE.md, AGENTS.md and docs/handoff.md: the current state, known failures and the next task.
- The spelling OPD1 TRCKER is intentional.

How to work:
- One thread = one focused task, on its own branch from the latest main. Never push to main. Never merge a pull request until I write "merge" or "ادمج" myself.
- Threads that run at the same time must not edit the same files. The coordinator splits the work so they don't collide. The docs (handoff, DECISIONS, requirements-raw) are updated by each thread for its own part; resolve their conflicts by keeping both sides.
- Commit explicit paths only and push after every step: a paused sandbox loses uncommitted work.
- Finish every task with the ship skill: local checks, green CI on the exact commit, the Windows installer link.
- Before a pull request, have the rules-reviewer agent check the diff. For a big change, run the deep-review skill.
- Never skip, disable or loosen a test or a screenshot check to get green. Fix the cause.
- The repo is public: no secrets, tokens, real logs, personal paths or match data.
- Lightness first (RAM, CPU, bundle size, Riot requests), then elegant design. Never add a runtime dependency or change the stack without asking me.
- Ask me only for product or visual decisions. Decide technical details yourself and tell me what you chose.
- When I report a problem from Windows, ask for the in-app log (Ctrl+Shift+L) or the raw-answers folder (Ctrl+Shift+D) if you need it.
- Write every new decision of mine into docs/requirements-raw.md and docs/DECISIONS.md. Update docs/handoff.md at the end of each task.

When you report to me:
- What changed, in simple words.
- What to test on Windows.
- The installer link.
- Anything that needs my decision.
No walls of jargon.
```
