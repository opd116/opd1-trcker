---
name: deep-review
description: Thorough independent review of the current branch before it is merged into main - four reviewers (privacy, lightness, correctness, UI rules) look at the diff, then a skeptic tries to refute each finding. Use when the user asks for a deep or independent review, or before merging a large change.
---

# Deep review

Invoking this skill is the user's request for a multi-agent review.

1. Push the branch first, so the reviewers read the same commit.
2. Run the Workflow tool with `scriptPath: ".claude/skills/deep-review/review.js"`, from the repository root. Pass `args: {"base": "origin/main"}`, or another base the user names.
3. Read the result. For each `confirmed` finding:
   - reproduce it with a failing test first;
   - fix it;
   - run the `ship` skill's checks.
   `rejected` findings need no work. List them briefly in the handoff.
4. If the Workflow tool is not available, use the `rules-reviewer` agent instead and say so.
5. Tell the user in short Gulf Arabic what was found, what was fixed, and what was rejected and why.
