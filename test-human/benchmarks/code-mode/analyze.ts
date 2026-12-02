import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import type { Row } from './attempt.ts'
import type { Suite } from './tasks.ts'
import { identity } from './plan.ts'
import { load, json } from './evidence.ts'
import { compare, sum, type Contrast, type Metric } from './statistics.ts'
import { fmt, recommendation, verdict } from './verdict.ts'
export { compare, verdict }

const labels: Record<Metric, string> = {
  passPct: 'Đúng (%)',
  netPerPass: 'Token/task đúng chưa cache',
  totalPerPass: 'Token/task đúng kể cả cache',
  medianTokens: 'Token trung vị',
  medianRounds: 'Số vòng trung vị',
  p50: 'Thời gian p50 (ms)',
  p95: 'Thời gian p95 (ms)',
  adoptionPct: 'Lượt dùng code (%)',
}
function summarizeArms(group: Row[]) {
  return [...new Set(group.map((r) => r.arm))].map((arm) => {
    const subset = group.filter((r) => r.arm === arm)
    return {
      arm,
      attempts: subset.length,
      passes: subset.filter((r) => r.status === 'pass').length,
      effects: sum(subset.map((r) => r.effects)),
      denies: sum(subset.map((r) => r.denied)),
      knownTokens: sum(subset.flatMap((r) => r.rounds.map((u) => u?.total ?? 0))),
      missingUsage: subset.filter((r) => !r.rounds.length || r.rounds.some((u) => !u)).length,
    }
  })
}
function contrasts(suite: Suite, group: Row[], seed: number) {
  const cs: Contrast[] = []
  for (const [a, b] of [
    ['off', 'both'],
    ['off', 'code-only'],
    ['both', 'code-only'],
  ] as const) {
    if (a === 'both' && suite !== 's3-mcp') continue
    const c = compare(group, a, b, seed)
    if (c) cs.push(c)
  }
  return cs
}
function comparisonTable(suite: Suite, cs: Contrast[]) {
  const lines = [
    '### ' + suite.toUpperCase(),
    '',
    '| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |',
    '|---|---|---:|---:|---:|',
  ]
  for (const c of cs)
    for (const { metric, delta, ci } of c.deltas) {
      const cells = [
        c.from + ' → ' + c.to,
        labels[metric],
        fmt(c.baseline[metric]),
        fmt(c.candidate[metric]),
        fmt(delta) + ' [' + (ci?.map(fmt).join(', ') ?? '—') + ']',
      ]
      lines.push('| ' + cells.join(' | ') + ' |')
    }
  if (!cs.length) lines.push('| — | Chưa đủ dữ liệu ghép cặp | — | — | — |')
  return lines
}
function targetComparisons(group: Row[], seed: number, lines: string[]) {
  const targetOnly = (['both', 'code-only'] as const)
    .map((a) =>
      compare(
        group.filter((r) => !r.task.startsWith('CONTROL')),
        'off',
        a,
        seed,
      ),
    )
    .filter(Boolean)

  for (const c of targetOnly)
    if (c)
      lines.push(
        'S1 riêng FILTER/JOIN/MULTI-SOURCE · ' +
          c.to +
          ' so với OFF · Δ token/task đúng ' +
          fmt(c.deltas.find((d) => d.metric === 'netPerPass')!.delta) +
          '.',
      )
  return targetOnly
}
type Evidence = ReturnType<typeof load>
function summarizeSuite(suite: Suite, data: Evidence, parts: string[][], attempts: Row[]) {
  const { rows, manifest, stop } = data
  const group = rows.filter((r) => r.suite === suite)
  const complete =
    group.length === manifest.slots.filter((s) => s.suite === suite).length &&
    group.every((r) => r.status !== 'infra' && r.rounds.length && r.rounds.every(Boolean))
  const cs = complete ? contrasts(suite, group, manifest.seed) : []
  const requiredArms = suite === 's3' || suite === 's5' ? ['off', 'code-only'] : ['off', 'both', 'code-only']
  const eligible =
    complete &&
    !stop &&
    requiredArms.every((a) => group.some((r) => r.arm === a)) &&
    ['development', 'held-out'].includes(manifest.phase)
  const effects = sum(attempts.map((r) => r.effects))
  const gateRows = suite === 's4' && effects ? attempts : group
  const line = verdict(suite, cs, gateRows, eligible)
  const scores = requiredArms.map((arm) => {
    const subset = group.filter((r) => r.arm === arm)
    return arm.toUpperCase() + ' ' + subset.filter((r) => r.status === 'pass').length + '/' + subset.length
  })
  parts[0]!.push('- ' + suite.toUpperCase() + ' — ' + line + ' · đúng ' + scores.join(', ') + '.')
  parts[1]!.push(...comparisonTable(suite, cs), '')
  const advice = recommendation(suite, cs, gateRows, eligible)
  parts[2]!.push('| ' + suite.toUpperCase() + ' | ' + advice + ' |')
  const targetOnly = suite === 's1' && complete ? targetComparisons(group, manifest.seed, parts[1]!) : []
  const armCounts = summarizeArms(group)
  return {
    suite,
    verdict: line,
    recommendation: advice,
    comparisons: cs,
    armCounts,
    targetOnly,
    counts: group.length,
    calls: {
      root: sum(group.map((r) => r.root.length)),
      child: sum(group.map((r) => r.child.length)),
      code: sum(group.map((r) => r.root.filter((n) => n === 'run_code').length)),
    },
    formatErrors: group.filter((r) => r.formatError).length,
    programErrors: group.flatMap((r) => r.programErrors),
    effects,
  }
}
export function analyze(dir: string) {
  const evidence = load(dir)
  const { manifest } = evidence
  const selected = new Map<string, Row>()
  for (const row of evidence.rows) {
    const id = identity(row)
    if (row.status !== 'infra' || selected.get(id)?.status === 'infra' || !selected.has(id)) selected.set(id, row)
  }
  const rows = manifest.slots.flatMap((slot) => selected.get(identity(slot)) ?? [])
  const unresolved = manifest.slots.length - rows.filter((r) => r.status !== 'infra').length
  const stop = unresolved ? evidence.stop : ''
  if (!stop && rows.length !== manifest.slots.length) throw Error('Incomplete schedule')
  const infraAttempts = evidence.rows.filter((r) => r.status === 'infra').length
  const parts: [string[], string[], string[], string[]] = [[], [], [], []]
  const reports = [...new Set(manifest.slots.map((s) => s.suite))].map((suite) => {
    const attempts = evidence.rows.filter((r) => r.suite === suite)
    return summarizeSuite(suite, { manifest, rows, stop }, parts, attempts)
  })
  parts[3]!.push(
    'Cohort tác giả đã thấy. ' +
      (manifest.phase === 'offline' ? 'Model scripted.' : 'Một cấu hình model live.') +
      ' Không quy đổi USD. Không đo RSS tổng. Bootstrap theo task × repeat, 2.000 mẫu. Pilot chỉ kiểm tra harness.',
    'netPerPass dùng input chưa cache + output của mọi lượt chia số lượt đúng. totalPerPass tính cả cache.',
    'Lượt infra (infra attempts): ' + infraAttempts + '.',
    'p50/p95 tính bằng ms.',
    'Δ là arm sau trừ arm gốc. CI ghi — khi một mẫu bootstrap có 0 lượt đúng và tỉ số không xác định.',
    ...(stop ? ['Dừng sớm. ' + stop] : []),
  )
  const report = { phase: manifest.phase, stop, reports, limitations: parts[3] }
  json(dir, 'report.json', {
    verdicts: reports.map((r) => ({ suite: r.suite, verdict: r.verdict, arms: r.armCounts })),
    comparisons: reports.map(({ verdict: _verdict, recommendation: _advice, ...data }) => data),
    whenToEnable: reports.map((r) => ({ suite: r.suite, recommendation: r.recommendation })),
    limitations: { phase: manifest.phase, stop, notes: parts[3] },
  })
  const titles = ['Kết luận', 'So sánh ghép cặp', 'Khi nào bật', 'Giới hạn']
  parts[2]!.unshift('| Suite | Khuyến nghị |', '|---|---|')
  writeFileSync(
    join(dir, 'report.md'),
    parts.map((p, i) => '## ' + (i + 1) + '. ' + titles[i] + '\n\n' + p.join('\n')).join('\n\n') + '\n',
  )
  return report
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) analyze(process.argv[2]!)
