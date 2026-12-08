export const meta = {
  name: 'deep-review',
  description: 'Review the branch diff against main in 4 dimensions, then try to refute every finding',
  whenToUse: 'Before merging a large change into main, or when the user asks for a thorough independent review',
  phases: [
    { title: 'Review', detail: 'privacy, lightness, correctness, UI rules' },
    { title: 'Verify', detail: 'one skeptic per finding' },
  ],
}

const base = (args && args.base) || 'origin/main'

const FINDINGS = {
  type: 'object',
  properties: {
    findings: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          file: { type: 'string' },
          line: { type: 'number' },
          title: { type: 'string' },
          rule: { type: 'string' },
          scenario: { type: 'string' },
        },
        required: ['file', 'title', 'scenario'],
      },
    },
  },
  required: ['findings'],
}

const VERDICT = {
  type: 'object',
  properties: { refuted: { type: 'boolean' }, reason: { type: 'string' } },
  required: ['refuted', 'reason'],
}

const COMMON = `You review only: never edit, commit or push. Run \`git fetch -q origin main\`, then read \`git diff --stat ${base}...HEAD\` and the changed code. Report only real defects this diff adds or makes worse, each with file, line, the rule or invariant it breaks, and a concrete failure scenario (inputs or state, then the wrong result). No style nits. An empty list is a fine answer.`

const DIMENSIONS = [
  {
    key: 'privacy',
    prompt: `Dimension: privacy and Riot safety. Hidden names (a live-incognito player's name is never requested; only the Riot ID + tag is hidden; remembered-name sources R145; name asks only between matches R153), the public repo (R214: no secrets, tokens, real logs, personal paths or raw payloads outside the anonymized captures), no writes to the Riot client.`,
  },
  {
    key: 'lightness',
    prompt: `Dimension: lightness and Riot requests. Extra or repeated remote calls, calls outside the throttle or ignoring holds and Retry-After (R160), refetched immutable match details, new polling, avoidable RAM, CPU or bundle growth, new runtime dependencies.`,
  },
  {
    key: 'correctness',
    prompt: `Dimension: correctness. Logic bugs, races between the poll loop, workers and commands, stage-transition mistakes, account switches, DB migrations (only appended, never edited), error paths, tests weakened or skipped.`,
  },
  {
    key: 'ui',
    prompt: `Dimension: UI rules (docs/compact-design.md). Text overlap or clipping at 700x860, 680x760 and Glance 420x420, fonts and colour tokens, missing values as an em dash, skeletons without text, no new status badges, tooltips naming a stat's scope, keyboard focus and accessibility.`,
  },
]

const results = await pipeline(
  DIMENSIONS,
  (d) => agent(`${COMMON}\n\n${d.prompt}`, { label: `review:${d.key}`, phase: 'Review', schema: FINDINGS }),
  (r, d) =>
    parallel(
      ((r && r.findings) || []).map((f) => () =>
        agent(
          `A reviewer claims this defect in the diff ${base}...HEAD of this repository:\n${JSON.stringify(f, null, 2)}\nTry to refute it: read the code and its tests and check whether the scenario can really happen. If you cannot confirm it, answer refuted=true. Never edit files.`,
          { label: `verify:${d.key}:${f.file}`, phase: 'Verify', schema: VERDICT },
        ).then((v) => ({ ...f, dimension: d.key, verdict: v })),
      ),
    ),
)

const all = results.filter(Boolean).flat().filter(Boolean)
const confirmed = all.filter((f) => f.verdict && !f.verdict.refuted)
log(`${all.length} findings, ${confirmed.length} confirmed`)
return {
  confirmed,
  rejected: all
    .filter((f) => !f.verdict || f.verdict.refuted)
    .map((f) => ({ file: f.file, title: f.title, reason: f.verdict ? f.verdict.reason : 'no verdict' })),
}
