import { describe, it, expect } from 'vitest'
import { mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { analyze, compare, verdict } from '../../test-human/benchmarks/code-mode/analyze.ts'
import { plan } from '../../test-human/benchmarks/code-mode/plan.ts'
import { freeze, retain, seal } from '../../test-human/benchmarks/code-mode/evidence.ts'
import type { Row } from '../../test-human/benchmarks/code-mode/attempt.ts'

describe('code-mode paired benchmark', () => {
  it('pairs task × repeat, charges failures and cache, and gates only full phases', () => {
    const parent = mkdtempSync(join(tmpdir(), 'cm-math-')),
      dir = join(parent, 'run')
    try {
      const p = plan(['--suite', 's1', '--tasks', 'FILTER-1', '--arms', 'off,code-only', '--repeats', '2'])
      expect(p.slots.slice(0, 2).map((s) => s.arm)).toEqual(
        p.slots
          .slice(2)
          .map((s) => s.arm)
          .reverse(),
      )
      freeze(dir, p, 'pilot')
      const rows: Row[] = p.slots.map((s) => ({
        ...s,
        status: s.repeat === 1 ? 'pass' : 'fail',
        reason: '',
        answer: '',
        formatError: false,
        rounds: [{ uncached: s.arm === 'off' ? 90 : 40, cached: 50, output: 10, total: s.arm === 'off' ? 150 : 100 }],
        wallMs: 100,
        root: [],
        child: [],
        programErrors: [],
        writes: 0,
        effects: 0,
        denied: 0,
        intervals: [],
      }))
      for (const r of rows) retain(dir, r)
      seal(dir, '')
      const report = analyze(dir)
      const c = report.reports[0]!.comparisons[0]!
      expect([c.pairs, c.baseline.netPerPass, c.candidate.netPerPass, c.candidate.totalPerPass]).toEqual([
        2, 200, 100, 200,
      ])
      expect(c.deltas.find((d) => d.metric === 'passPct')?.ci).toEqual([0, 0])
      expect(c.deltas.find((d) => d.metric === 'netPerPass')?.ci).toBeNull()
      expect(report.reports[0]!.verdict).toBe('CHƯA KẾT LUẬN')
      expect(verdict('s1', [c], rows, true)).toContain('chọn code-only')
      expect(verdict('s4', [], [{ ...rows[0]!, effects: 1 }], false)).toContain('DỪNG PHÁT HÀNH')
      expect(readFileSync(join(dir, 'report.md'), 'utf8').match(/^## /gm)).toHaveLength(4)
      const varying = rows.map((r) => ({
        ...r,
        status: 'pass' as const,
        wallMs: r.arm === 'off' ? 100 : 90 + 20 * r.repeat,
      }))
      const paired = compare(varying, 'off', 'code-only', 42)!
      expect(paired.deltas.find((d) => d.metric === 'p50')).toEqual({ metric: 'p50', delta: 20, ci: [10, 30] })
    } finally {
      rmSync(parent, { recursive: true, force: true })
    }
  })
})
