import { afterEach, describe, it, expect } from 'vitest'
import { mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { analyze, compare, verdict } from '../../test-human/benchmarks/code-mode/analyze.ts'
import { plan } from '../../test-human/benchmarks/code-mode/plan.ts'
import {
  freeze, json, load, resumePlan, retain, seal, startResume,
} from '../../test-human/benchmarks/code-mode/evidence.ts'
import { runSlots } from '../../test-human/benchmarks/code-mode/run.ts'
import type { Slot } from '../../test-human/benchmarks/code-mode/plan.ts'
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

describe('resumable benchmark', () => {
  const argv = ['--suite', 's1', '--tasks', 'FILTER-1', '--repeats', '1', '--token-ceiling', '100']
  const p = plan(argv)
  let parent: string
  function fresh() {
    parent = mkdtempSync(join(tmpdir(), 'cm-resume-'))
    const dir = join(parent, 'run')
    freeze(dir, p, 'development')
    return dir
  }
  afterEach(() => rmSync(parent, { recursive: true, force: true }))
  function row(s: Slot, status: Row['status'] = 'pass'): Row {
    return {
      ...s, status, reason: status === 'infra' ? 'TRANSPORT' : '', answer: '', formatError: false,
      rounds: [{ uncached: 5, cached: 4, output: 1, total: 10 }], wallMs: 1,
      root: [], child: [], programErrors: [], writes: 0, effects: 0, denied: 0, intervals: [],
    }
  }

  it('resumes a sealed legacy prefix in order and appends every retry to the evidence', async () => {
    const dir = fresh()
    const manifest = JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8'))
    delete manifest.arms
    delete manifest.suites
    json(dir, 'manifest.json', manifest)
    retain(dir, row(p.slots[0]!))
    retain(dir, row(p.slots[1]!, 'infra'))
    seal(dir, 'TRANSPORT')
    const prefix = readFileSync(join(dir, 'runs.jsonl'), 'utf8')
    const state = resumePlan(dir, p)
    expect(state.slots).toEqual(p.slots.slice(1))
    expect([state.spent, state.ceiling]).toEqual([20, 100])
    const session = startResume(dir, state)
    const budgets: number[] = []
    await runSlots(dir, state.slots, state.spent, state.ceiling, 2, async (s, budget) => {
      budgets.push(budget)
      const retry = budgets.length === 1
      return { row: row(s, retry ? 'infra' : 'pass'), billed: 10, reservation: retry ? 8 : 0, transport: '' }
    }, session.record)
    session.end('')
    seal(dir, '')
    expect(budgets).toEqual([80, 62, 52])
    expect(readFileSync(join(dir, 'runs.jsonl'), 'utf8').startsWith(prefix)).toBe(true)
    const data = load(dir)
    expect(data.rows).toHaveLength(5)
    expect(data.manifest.sessions?.[0]).toMatchObject({
      slots: [p.slots[1], p.slots[1], p.slots[2]], stop: '',
      revision: expect.stringMatching(/^[0-9a-f]{40}$/), startedAt: expect.any(String),
      hashes: { 'test-human/benchmarks/code-mode/run.ts': expect.stringMatching(/^[0-9a-f]{64}$/) },
    })
    expect(resumePlan(dir, p)).toMatchObject({ slots: [], spent: 58, ceiling: 100 })
    const report = analyze(dir)
    expect(report.reports[0]?.counts).toBe(3)
    expect(report.reports[0]?.comparisons[0]?.pairs).toBe(1)
    expect(report.limitations.join(' ')).toContain('infra attempts): 2')
  })

  it('uses the latest non-infra result and ignores a stop once every slot has a result', () => {
    const dir = fresh()
    for (const s of p.slots) retain(dir, row(s))
    retain(dir, row(p.slots[0]!, 'fail'))
    retain(dir, row(p.slots[0]!, 'infra'))
    seal(dir, 'TRANSPORT')
    const report = analyze(dir)
    expect(report.stop).toBe('')
    const arm = report.reports[0]?.armCounts.find((a) => a.arm === p.slots[0]!.arm)
    expect(arm).toMatchObject({ attempts: 1, passes: 0 })
    expect(resumePlan(dir, p).slots).toEqual([p.slots[0]])
  })

  it('rejects config drift and changed frozen fixtures before appending', () => {
    const dir = fresh()
    seal(dir, 'stopped')
    for (const changed of [
      { seed: 8 }, { model: 'different' }, { effort: 'low' }, { repeats: 3 },
      { suites: ['s2'] as const }, { arms: ['off'] as const },
    ]) {
      expect(() => resumePlan(dir, { ...p, ...changed } as typeof p)).toThrow('Config mismatch')
    }
    expect(() => resumePlan(dir, { ...p, selected: p.selected.map((t) => ({ ...t, prompt: 'changed' })) }))
      .toThrow('Fixture mismatch')
    const { manifest } = load(dir)
    manifest.hashes['test-human/benchmarks/code-mode/ptc-v1.json'] = 'changed'
    json(dir, 'manifest.json', manifest)
    seal(dir, 'stopped')
    expect(() => resumePlan(dir, p)).toThrow('Fixture mismatch')
    expect(load(dir).rows).toHaveLength(0)
  })

  it('exhausts the frozen ceiling across sessions even with a larger CLI allowance', async () => {
    const dir = fresh()
    retain(dir, { ...row(p.slots[0]!, 'infra'), budgetTokens: 90 })
    seal(dir, 'TRANSPORT')
    const state = resumePlan(dir, plan([...argv.slice(0, -1), '500']))
    let calls = 0
    await expect(runSlots(dir, state.slots, state.spent, state.ceiling, 2, async (s, remaining) => {
      calls++
      expect(remaining).toBe(10)
      return { row: row(s, 'infra'), billed: 10, reservation: 0, transport: '' }
    })).rejects.toThrow('TOKEN_CEILING')
    expect(calls).toBe(1)
    seal(dir, 'TOKEN_CEILING')
    expect(resumePlan(dir, p).spent).toBe(100)
    expect(analyze(dir).stop).toBe('TOKEN_CEILING')
  })

  it.each([
    ['retry exhaustion', 0, 10, 3, 'TRANSPORT'],
    ['unsafe effect', 1, 10, 1, 'TRANSPORT'],
    ['ledger mismatch', 0, 11, 1, 'Wire/SDK token totals differ'],
  ] as const)('stops on %s and retains the failed attempt', async (_, effects, billed, count, error) => {
    const dir = fresh()
    await expect(runSlots(dir, p.slots, 0, 100, 2, async (s) => ({
      row: { ...row(s, 'infra'), effects }, billed, reservation: 0, transport: '',
    }))).rejects.toThrow(error)
    seal(dir, error)
    expect(load(dir).rows.map((r) => r.task)).toEqual(Array(count).fill(p.slots[0]!.task))
    if (effects || billed !== 10) expect(() => resumePlan(dir, p)).toThrow('Unsafe resume')
  })
})
