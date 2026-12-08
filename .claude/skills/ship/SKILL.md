---
name: ship
description: Finish an OPD1 TRCKER change - verify locally, push, get CI green on the exact commit (regenerating the Compact references when pixels changed on purpose), get the Windows installer link, update the handoff, and report to the user in Gulf Arabic. Use when a task's code is done, or when the user asks for a build or an installer.
---

# Ship a change

Work on your own branch, never on `main`. Merge only when the user says so in their own words.

## 1. Local checks (repository root, all must pass)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix ui run check
npm --prefix ui run test
(cd ui && npx playwright test --trace off)
npm --prefix ui run build
```

- The visual references are skipped locally (`VISUAL_BASELINES=1` runs them in CI's pinned image only).
- Do not edit UI files while Playwright runs: Vite's hot reload makes unrelated tests fail.
- After the build, `ui/dist` must hold no DEV demo code.

## 2. Commit and push

- Commit explicit paths only: `git add <new files>` then `git commit -m "<type>: <summary>" -- <paths>`.
- Conventional message, push right away: `git push -u origin <branch>`.
- Never commit secrets, tokens, real logs, personal paths or match data (the repo is public, R214).

## 3. CI on the exact head (`.github/workflows/build.yml`)

- A push runs `checks`: Rust and the whole Playwright suite, the 37 Compact references included.
- **Pixels changed on purpose** (a visible UI change): dispatch the baselines job, pull the commit it adds, and look at every changed PNG before trusting it.

  ```bash
  gh api -X POST repos/opd116/opd1-trcker/actions/workflows/build.yml/dispatches -f ref=<branch> -f 'inputs[update_baselines]=true'
  ```

  - It renders in the pinned image and commits `test(ui): establish approved Compact visual references` to the branch.
  - Adding or removing a reference? Change these three together: the `BASELINES` list in `ui/tests/visual-baseline.spec.ts`, the count guard (`-ne 37`), and the state list in the `baselines-commit` step.
- **Installer:** dispatch with `inputs[update_baselines]=false`. A bot's commit starts no run by itself. The `build / installer` job uploads `OPD1-TRCKER-<version>-setup`; the link for the user is the run page, Artifacts section.
- **A failure:**
  1. Read the job log (`gh api repos/opd116/opd1-trcker/actions/jobs/<id>/logs`).
  2. Reproduce it, fix it, push.
  3. Never skip, disable or loosen a test. Make a flaky test load-robust by waiting for the real event.

## 4. Docs

- `docs/handoff.md`: commit, what changed, verification, known failures, next task.
- The user's new decisions go in `docs/requirements-raw.md` and `docs/DECISIONS.md`.

## 5. Report to the user (short Gulf Arabic, no jargon)

- What changed, in plain words.
- The installer link.
- A short list of what to test on Windows with VALORANT.
- Anything that still needs their decision.

When the user approves a merge, merge with a merge commit, as the earlier pull requests were.
