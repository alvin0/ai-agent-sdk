import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import { createDecisionRuntime, DecisionAdapter, defineDecisionProviderPlugin } from '@alvin0/ai-agent-sdk-decision-adapter'
import type { DecisionRequest } from '@alvin0/ai-agent-sdk-decision-adapter'

const fixture = new URL('../fixtures/parity/decision/runtime-glue.json', import.meta.url)

it('replays decision registration, retry, and cleanup recorded from TypeScript', async () => {
  const events: unknown[] = []
  let first: DecisionRequest | undefined
  const result = { model: 'm', answers: { q: { type: 'boolean', value: true } } } as const
  const model = { provider: 'fixture', id: 'm', name: 'M' }
  const input = { state: 'example', questions: { q: { type: 'boolean', instructions: 'Decide' } } } as const
  const retryPolicy = { mode: 'normal', maxRetries: 1, retryableCodes: ['RATE_LIMIT'],
    backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 } } as const
  const failure = new ModelError('limit', 'RATE_LIMIT', { providerRetryAfterMs: 1 })
  class Adapter extends DecisionAdapter {
    override async resolveModel() { events.push('prepare'); return model }
    override async evaluate(request: DecisionRequest) {
      events.push({ effect: 'evaluate', sameRequest: first === undefined || first === request,
        frozen: Object.isFrozen(request), state: request.state })
      if (!first) { first = request; throw failure }
      return result
    }
  }
  const adapter = new Adapter()
  const plugin = defineDecisionProviderPlugin({ id: 'plugin', routes: ['fixture'], setup(registrar) {
    events.push('setup')
    const registration = registrar.registerAdapter(['fixture'], adapter)
    return () => { events.push('cleanup'); registration.dispose() }
  } })
  const runtime = createDecisionRuntime({ providers: [plugin], retryPolicy,
    context: { recordProviderRetry: value => events.push({ effect: 'retry', value }) } })
  const handle = runtime.decisionModel({ provider: 'fixture', model: 'm' })
  const returned = await handle.evaluate(input)
  await runtime.close()
  await runtime.close()
  const closed = await handle.evaluate(input).catch((error: ModelError) => error.code)
  const actual = { model, input, retryPolicy, events, closed, returned }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
