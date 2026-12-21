import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { createContextOptimizer } from '../../packages/core/src/agent/memory/context-optimizer.ts'
import { createMemorySpillStore } from '../../packages/core/src/agent/tool/output-budget.ts'
import { createTextMessage } from '../../packages/core/src/message/index.ts'
import fixture from '../fixtures/parity/memory/milestones.json'

it('replays milestone scheduling, archive and invalidation recorded from TypeScript', async () => {
  const history = new History()
  for (const text of fixture.inputs) history.append({ kind: 'user', message: createTextMessage(text) })
  const effects: string[] = []
  const optimizer = createContextOptimizer({
    store: createMemorySpillStore(),
    async archive(_snapshot, milestone) { effects.push(milestone.id) },
  })
  for (const milestone of fixture.milestones) optimizer.completeMilestone(milestone)
  for (const [index, command] of fixture.commands.entries()) {
    const messages = history.messages().map((message, index) => command === 'redact' && index === 1
      ? { ...message, content: [{ type: 'text' as const, text: 'Redacted evidence' }] } : message)
    const result = await optimizer.hooks.beforeStep!({
      turn: 0, step: 0, messages, snapshot: history.snapshot(),
      signal: new AbortController().signal, async emit() {},
    })
    if (result.kind !== 'proceed') throw new Error('Expected projection to proceed')
    const { compactedMilestones: compacted, skippedMilestones: skipped } = optimizer.metrics()
    const text = (result.messages ?? messages).flatMap(message =>
      message.content.flatMap(block => block.type === 'text' ? [block.text] : []))
    expect({ text, effects: effects.splice(0), compacted, skipped }).toEqual(fixture.rows[index])
  }
})
