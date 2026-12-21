import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { ContextCompactor, type ContextCompactorOptions } from '../../packages/core/src/agent/memory/compaction.ts'
import { resolveCompactionConfig } from '../../packages/core/src/agent/memory/compaction-config.ts'
import type { BeforeStepContext, RequestErrorContext } from '../../packages/core/src/agent/loop/events.ts'
import { createTextMessage } from '../../packages/core/src/message/index.ts'
import recording from '../fixtures/parity/memory/compaction.json'

it.each(recording)('replays recorded $scenario compaction planning', async row => {
  const history = new History()
  for (const text of row.inputs) history.append({ kind: 'user', message: createTextMessage(text) })
  const effects: string[] = []
  let dispatched = false
  const compactor = new ContextCompactor({
    policy: resolveCompactionConfig({ auto: true, maxInputTokens: row.scenario === 'below-pressure' ? 5000 : 500,
      retainTokens: 10, maxOverflowRetries: 1, compactionRetries: 0 }),
    history: () => history, system: () => 'Keep constraints.', tools: () => [],
    config: () => ({ provider: 'fixture', model: 'model' }),
    lifecycle: () => ({
      async fire(name: string) {
        effects.push(name)
        return name === 'PreCompact' && row.scenario === 'blocked' ? { decision: 'block' } : undefined
      },
      assertRunning() {},
    }),
    registry: {
      async resolveModelInfo() {
        effects.push('resolve')
        return { maxOutputTokens: 100, context: { contextWindow: 6000 } }
      },
      async prepareCall(config: object) {
        effects.push('prepare')
        return { config, stream() {
          dispatched = true
          effects.push('stream')
          return {
            async *[Symbol.asyncIterator]() {
              yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Keep the original goal.' } }
              yield { type: 'finish', reason: { kind: 'stop' } }
            },
            report: Promise.resolve({}),
          }
        } }
      },
    },
  } as unknown as ContextCompactorOptions)
  const context: BeforeStepContext = {
    signal: new AbortController().signal, turn: 1, step: 1,
    messages: history.messages(), snapshot: history.snapshot(),
    emit: async event => { effects.push(event.type) },
  }
  const result = row.scenario === 'below-pressure' ? await compactor.beforeStep(context)
    : row.scenario === 'overflow' ? await compactor.onRequestError({
      ...context, failure: { code: 'CONTEXT_WINDOW_EXCEEDED' },
    } as unknown as RequestErrorContext)
    : await compactor.compactNow(context.signal)
  const portable = typeof result === 'object' && result !== null
    ? (({ compactionId: _id, ...fields }) => fields)(result) : result
  expect({ result: portable ?? null, effects, dispatched, entries: history.entries().map(entry => entry.event.kind) })
    .toEqual({ result: row.result, effects: row.effects, dispatched: row.dispatched, entries: row.entries })
})
