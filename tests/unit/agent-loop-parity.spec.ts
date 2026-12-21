import { expect, it } from 'vitest'
import { cases, replayAgentLoop } from '../fixtures/parity/agent-loop/replay.ts'
import recording from '../fixtures/parity/agent-loop/typescript.json' with { type: 'json' }
import { runTurn, History } from '../../packages/core/src/agent-public.ts'
import { ModelRegistry } from '../../packages/core/src/index.ts'

it.each(cases)('matches the TypeScript recording for $name', async test => {
  const expected = recording.find(entry => entry.name === test.name)
  expect(expected).toBeDefined()
  await expect(replayAgentLoop(test)).resolves.toEqual(expected)
})

it.each([undefined, Symbol('hook error'), { code: 'CUSTOM' }])(
  'keeps the original rejection from a turn-end hook (%s)',
  async failure => {
    const history = new History()
    const stream = runTurn({
      history, registry: new ModelRegistry(), config: { provider: 'fixture', model: 'gpt-6-luna' },
      signal: AbortSignal.abort(),
      hooks: { onTurnEnd() { throw failure } },
    })
    const drain = async () => {
      for await (const _event of stream) { /* Drain through terminal recovery. */ }
    }
    await expect(drain()).rejects.toBe(failure)
  },
)
