import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { defineAgent, ModelAdapter, ModelError, ModelRegistry, withFailover,
  type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'

type Case = 'transport' | 'invalid' | 'visible' | 'cooldown'
function configured(scenario: Case, requests: string[]) {
  class Adapter extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(input.provider + '/' + input.model)
      if (input.provider === 'first' && scenario !== 'visible') {
        throw new ModelError('rejected', scenario === 'invalid' ? 'INVALID_REQUEST' : 'TRANSPORT')
      }
      const text = input.provider === 'first' ? 'partial' : 'ok'
      yield { type: 'block-start', index: 0, blockType: 'text' }
      yield { type: 'text-delta', index: 0, text }
      yield { type: 'block-end', index: 0, block: { type: 'text', text } }
      yield { type: 'usage', usage: { inputTokens: 3, outputTokens: 2 } }
      if (input.provider === 'first') throw new ModelError('interrupted', 'TRANSPORT')
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['pool'], withFailover([
    { provider: 'first', model: 'a', adapter: new Adapter() },
    { provider: 'spare', model: 'b', adapter: new Adapter() },
  ], { now: () => 1_000 }))
  return registry
}

async function run(registry: ModelRegistry) {
  const agent = defineAgent({ id: 'helper', provider: 'pool', model: 'auto', instructions: 'Help' })
  let error: string | undefined
  let visible = ''
  const session = agent.createSession({ registry, hooks: {
    onRequestError({ failure }) { error = failure.code; return 'fail' },
  } })
  try {
    const { report } = await session.run('hello', {
      onEvent(event) { if (event.type === 'text-delta') visible += event.text },
    })
    return { visible, tokens: report.usage.reported.totalTokens ?? 0, ...(error ? { error } : {}) }
  } finally { await session.close() }
}

async function sample(scenario: Case) {
  const requests: string[] = []
  const registry = configured(scenario, requests)
  const runs = [await run(registry)]
  if (scenario === 'cooldown') runs.push(await run(registry))
  return { requests, runs }
}

const path = process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'
const fixture = JSON.parse(readFileSync(path, 'utf8')) as { failover: Record<Case, unknown> }
it.each(['transport', 'invalid', 'visible', 'cooldown'] as const)('matches Rust failover for %s', async scenario => {
  expect(await sample(scenario)).toEqual(fixture.failover[scenario])
})
