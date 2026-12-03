import { median } from '../../evaluation/bundle-statistics.ts'
import { validatePtcAttempts } from '../../spikes/ptc-integrity.ts'
import type { Arm } from './tasks.ts'
import type { Row } from './attempt.ts'
import { random } from './plan.ts'
export const sum = (xs: number[]) => xs.reduce((a, b) => a + b, 0)
const percentile = (xs: number[], q: number) =>
  xs.toSorted((a, b) => a - b)[Math.max(0, Math.ceil(q * xs.length) - 1)] ?? null
const totals = (r: Row) => sum(r.rounds.map((u) => u!.total))
function metrics(rows: Row[]) {
  const passes = rows.filter((r) => r.status === 'pass').length
  const all = rows.map(totals)
  return {
    passPct: (100 * passes) / rows.length,
    netPerPass: passes ? sum(rows.flatMap((r) => r.rounds.map((u) => u!.uncached + u!.output))) / passes : null,
    totalPerPass: passes ? sum(all) / passes : null,
    medianTokens: median(all),
    medianRounds: median(rows.map((r) => r.rounds.length)),
    p50: median(rows.map((r) => r.wallMs)),
    p95: percentile(
      rows.map((r) => r.wallMs),
      0.95,
    ),
    adoptionPct: (100 * rows.filter((r) => r.root.includes('run_code')).length) / rows.length,
  }
}
export type Metric = keyof ReturnType<typeof metrics>
const keys: Metric[] = [
  'passPct',
  'netPerPass',
  'totalPerPass',
  'medianTokens',
  'medianRounds',
  'p50',
  'p95',
  'adoptionPct',
]
const diff = (a: number | null, b: number | null) => (a === null || b === null ? null : b - a)
export function compare(rows: Row[], from: Arm, to: Arm, seed: number) {
  const samples = 2000
  const left = rows.filter((r) => r.arm === from)
  const right = left.map((l) => rows.find((r) => r.task === l.task && r.repeat === l.repeat && r.arm === to))
  if (!left.length || right.some((r) => !r)) return null
  const b = right as Row[]
  // Reuse the frozen two-arm validator after projecting this contrast to BASE/PTC.
  const tasks = [...new Set(left.map((r) => r.task))].map((id) => ({ id, category: left[0]!.suite }))
  for (const repeat of new Set(left.map((r) => r.repeat))) {
    const pairRows = [...left, ...b].filter((r) => r.repeat === repeat)
    validatePtcAttempts(
      tasks,
      1,
      pairRows.map((r) => ({
        ...r,
        category: r.suite,
        arm: r.arm === from ? 'BASE' : 'PTC',
        repeat: 0,
        status: r.status === 'pass' ? 'passed' : 'failed',
        totalTokens: totals(r),
        elapsedMs: r.wallMs,
      })),
    )
  }
  const baseline = metrics(left),
    candidate = metrics(b),
    rng = random(seed)
  const draws: Record<string, number[]> = Object.fromEntries(keys.map((k) => [k, []]))
  for (let i = 0; i < samples; i++) {
    const indices = left.map(() => Math.floor(rng() * left.length))
    const a = metrics(indices.map((j) => left[j]!)),
      c = metrics(indices.map((j) => b[j]!))
    for (const k of keys) {
      const d = diff(a[k], c[k])
      if (d !== null) draws[k]!.push(d)
    }
  }
  const deltas = keys.map((k) => ({
    metric: k,
    delta: diff(baseline[k], candidate[k]),
    ci: draws[k]!.length === samples ? [percentile(draws[k]!, 0.025), percentile(draws[k]!, 0.975)] : null,
  }))
  return { from, to, pairs: left.length, baseline, candidate, deltas }
}
export type Contrast = NonNullable<ReturnType<typeof compare>>
