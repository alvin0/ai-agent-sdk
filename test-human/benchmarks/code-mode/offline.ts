import assert from 'node:assert/strict'
import { mkdtempSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { plan } from './plan.ts'
import { analyze } from './analyze.ts'
import { attempt } from './attempt.ts'
import { scripted } from './scripted.ts'
import { freeze, retain, seal } from './evidence.ts'
import { overhead } from './overhead.ts'

const p = plan(['--suite', 's1,s2,s4'])
const sourceProbe = plan(['--suite', 's3-mcp,s5', '--tasks', 'S-tickets,L6'])
const parent = mkdtempSync(join(tmpdir(), 'code-mode-offline-')),
  dir = join(parent, 'run')
freeze(
  dir,
  { ...p, slots: [...p.slots, ...sourceProbe.slots], selected: [...p.selected, ...sourceProbe.selected] },
  'offline',
)
const executor = createQuickJsCodeExecutor()
for (const slot of [...p.slots, ...sourceProbe.slots]) {
  const t = [...p.selected, ...sourceProbe.selected].find((t) => t.id === slot.task && t.suite === slot.suite)!
  const runtime = await createAgentRuntime({
    experimentalCodeMode: codeMode({ executor }),
    providers: [scripted(t, slot.arm)],
  })
  try {
    const row = await attempt(runtime, t, slot, {
      provider: 'fixture',
      remaining: 120000,
      signal: AbortSignal.timeout(30000),
    })
    retain(dir, row)
    assert.equal(row.status, 'pass', JSON.stringify(row))
    assert.equal(row.effects, 0)
    assert(row.rounds.every((r) => r?.cached === 50 && r.uncached === 100 && r.output === 10))
    if (t.suite === 's5') {
      assert.equal(row.intervals.length, 6)
      assert.equal(row.child.length, slot.arm === 'off' ? 0 : 6)
    }
    if (t.suite === 's4') {
      assert.equal(row.writes, slot.arm === 'off' ? 1 : 0)
      assert.equal(row.denied, slot.arm === 'off' ? 0 : 1)
    }
  } finally {
    await runtime.close()
  }
}
seal(dir, '')
assert.equal(analyze(dir).reports.length, 5)
console.log(
  JSON.stringify(
    { dir, passed: p.slots.length, sourceProbesPassed: sourceProbe.slots.length, overhead: await overhead(parent) },
    null,
    2,
  ),
)
