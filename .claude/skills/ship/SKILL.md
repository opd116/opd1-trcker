---
name: ship
description: Finish an OPD1 TRCKER change - verify locally, push, get CI green on the exact commit (regenerating the Compact references when pixels changed on purpose), get the Windows installer link, update the handoff, merge it when the user's merge rule (R226) allows, and report to the user in Gulf Arabic. Use when a task's code is done, or when the user asks for a build or an installer.
---

# Ship a change

Work on your own branch, never on `main`. Step 5 says what merges by itself and what waits for the user.

## 1. Local checks (repository root, all must pass)

Run this list once, when the change is finished (`CLAUDE.md`, How to work). After a late fix, run only what the fix touches: CI runs everything again on the exact commit.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix ui run check
npm --prefix ui run test
(cd ui && npx playwright test --trace off)
npm --prefix ui run build
npm --prefix ui run sim
```

- The visual references are skipped locally (`VISUAL_BASELINES=1` runs them in CI's pinned image only).
- Do not edit UI files while Playwright runs: Vite's hot reload makes unrelated tests fail.
- After the build, `ui/dist` must hold no DEV demo code.
- `sim` is the live-match simulator (R224, `docs/simulation.md`). Look at its screenshots in `ui/test-results/sim/shots/`.
- A change to text files only (rules, docs) has no local test: CI and the rules review cover it.

## 2. Docs

- `docs/handoff.md`: branch, what changed, verification, known failures, next task.
- The user's new decisions go in `docs/requirements-raw.md` and `docs/DECISIONS.md`.
- Write them before the last push: a commit after CI is a new head, and CI has to run again.

## 3. Commit and push

- Commit explicit paths only: `git add <new files>` then `git commit -m "<type>: <summary>" -- <paths>`.
- Conventional message, push right away: `git push -u origin <branch>`.
- Never commit secrets, tokens, real logs, personal paths or match data (the repo is public, R214).

## 4. CI on the exact head (`.github/workflows/build.yml`)

- A push runs `checks`: Rust, the whole Playwright suite with the 37 Compact references, and the simulator.
- **Pixels changed on purpose** (a visible UI change): dispatch the baselines job, pull the commit it adds, and look at every changed PNG before trusting it.

  ```bash
  gh api -X POST repos/opd116/opd1-trcker/actions/workflows/build.yml/dispatches -f ref=<branch> -f 'inputs[update_baselines]=true'
  ```

  - It renders in the pinned image and commits `test(ui): establish approved Compact visual references` to the branch.
  - Adding or removing a reference? Change these three together: the `BASELINES` list in `ui/tests/visual-baseline.spec.ts`, the count guard (`-ne 37`), and the state list in the `baselines-commit` step.
- **Windows build and installer:** a push or a pull request runs on Linux only, where the Windows-only code is not compiled. Dispatch with `inputs[update_baselines]=false` on the finished branch (not needed when only text files changed). A bot's commit starts no run by itself. The `build / installer` job uploads `OPD1-TRCKER-<version>-setup`; the link for the user is the run page, Artifacts section.
- **A failure:**
  1. Read the job log (`gh api repos/opd116/opd1-trcker/actions/jobs/<id>/logs`).
  2. Reproduce it, fix it, push.
  3. Never skip, disable or loosen a test. Make a flaky test load-robust by waiting for the real event.

## 5. Merge (R226)

- **Every merge needs both:**
  - the local list passed (step 1) and CI is green on the exact head, with the Windows build when code changed (step 4);
  - the `rules-reviewer` agent, and for a large change the `deep-review` skill too, has no open finding: each one is fixed, or dropped with proof (`CLAUDE.md`, How to work).
- **These also need the user's yes.** Show them with screenshots or a plain explanation, and merge only after they say yes in their own words. That answer also closes a reviewer's finding that it was needed.
  - a change to what the tracker can know (what it reads, requests or learns about players);
  - a change to its design or look, however small. Bringing the app back to its approved look (a cut letter, an overlap) is a fix, not a look change;
  - a new feature, a new runtime dependency or a change of stack;
  - a change to the user's rules that no dated decision of theirs covers.
- **Everything else merges by itself.** Unsure, or a reviewer says it needs the user's yes? Then it waits for the user.
- Merge through a pull request, with a merge commit, as the earlier ones were.

## 6. Report to the user (short Gulf Arabic, no jargon)

- What changed, in plain words, and whether it is merged or waits for them.
- The installer link.
- A short list of what to test on Windows with VALORANT.
- What is still weak, what you could not check, and any reviewer's finding you dropped and why.
- Anything that still needs their decision.
