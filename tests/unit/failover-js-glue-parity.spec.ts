import { expect, it } from 'vitest'
import { ModelAdapter, type PreparedAdapterCall } from '../../packages/core/src/contract/adapter.ts'
import type { ModelInfo } from '../../packages/core/src/contract/model-info.ts'
import { ModelError } from '../../packages/core/src/errors/model-error.ts'
import { withFailover } from '../../packages/core/src/runtime/with-failover.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'
import fixture from '../fixtures/parity/runtime/failover-js-glue.json' with { type: 'json' }

async function record() {
  const effects: unknown[][] = []
  const primaryFailure = new ModelError('credentials unavailable', 'AUTH')
  const stop = { reason: 'consumer stopped' }
  class Member extends ModelAdapter {
    constructor(readonly id: string) { super() }
    override async listModels(provider: string): Promise<readonly ModelInfo[]> {
      effects.push(['list', this.id, provider])
      return this.id === 'primary' ? [] : [{ provider, id: 'backup-model', name: 'Backup model' }]
    }
    override async prepareCall(provider: string, model: string): Promise<PreparedAdapterCall> {
      effects.push(['prepare', this.id, provider, model])
      if (this.id === 'primary') throw primaryFailure
      return { model: { provider, id: model, name: 'Backup model' }, stream: () => this.stream() }
    }
    override async *stream(): AsyncGenerator<StreamChunk> {
      try {
        effects.push(['stream', this.id])
        yield { type: 'finish', reason: { kind: 'stop' }, replayState: { response: { value: 'opaque' } } }
      } finally {
        effects.push(['close', this.id])
      }
    }
  }
  const adapter = withFailover([
    { adapter: new Member('primary'), provider: 'a', id: 'primary' },
    { adapter: new Member('backup'), provider: 'b', model: 'backup-model', id: 'backup' },
  ], {
    now: () => 0,
    onFailover: event => effects.push(['switch', event.from, event.to, event.failure.code, event.cooldownMs]),
  })
  const models = await adapter.listModels('route')
  const prepared = await adapter.prepareCall('route', 'requested')
  const iterator = prepared.stream({ provider: 'route', model: 'requested', messages: [] })[Symbol.asyncIterator]()
  const first = await iterator.next()
  const closed = await iterator.return!(stop)
  const after = await adapter.listModels('route')
  const reject = withFailover([{ adapter: new Member('primary'), provider: 'a' }], {
    shouldFailover: () => false,
  })
  let rejectedByIdentity = false
  try { await reject.prepareCall('route', 'requested') } catch (error) { rejectedByIdentity = error === primaryFailure }
  return { effects, models, after, prepared: prepared.model, first, closed,
    closedByIdentity: closed.value === stop, rejectedByIdentity }
}

it('replays TypeScript failover discovery, prepared streaming and early closure', async () => {
  expect(await record()).toEqual(fixture)
})
