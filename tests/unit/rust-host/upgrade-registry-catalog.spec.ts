import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { ModelAdapter, ModelRegistry, type ModelInfo, type StreamChunk } from '@alvin0/ai-agent-sdk-core'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'),
  'registry_catalog.json')
const model = { provider: 'offline', id: 'gpt-6-luna', name: 'Example é🦋' }
class Listed extends ModelAdapter {
  rows: ModelInfo[] = []
  readonly calls: string[] = []
  override listModels(provider: string) {
    this.calls.push(provider)
    return Promise.resolve(this.rows)
  }
  async *stream(): AsyncIterable<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
}

function reason(error: { code: string, message: string }) {
  return { code: error.code, message: error.message }
}

async function invalid() {
  const registry = new ModelRegistry({ maxCatalogModels: 2 })
  const adapter = new Listed()
  registry.registerAdapter(['offline'], adapter)
  const failed = []
  for (const rows of [
    [model, model], [model, model, model], [{ ...model, id: '' }], [{ ...model, name: '' }],
    [{ ...model, provider: 'wrong' }],
  ]) {
    adapter.rows = rows
    failed.push(await registry.listModels('offline').catch(reason))
  }
  failed.push(await registry.listModels('missing').catch(reason))
  return { failed, calls: adapter.calls }
}

async function bytes() {
  const size = Buffer.byteLength(JSON.stringify([model]))
  const results = []
  for (const maxCatalogBytes of [size, size - 1]) {
    const registry = new ModelRegistry({ maxCatalogBytes })
    const adapter = new Listed()
    adapter.rows = [model]
    registry.registerAdapter(['offline'], adapter)
    results.push(await registry.listModels('offline').catch(reason))
  }
  return { size, results }
}

it('checks list and catalog generations, byte limits, duplicate ids and route ownership', async () => {
  const registry = new ModelRegistry()
  const adapter = new Listed()
  registry.registerAdapter(['offline'], adapter)
  const snapshots = []
  for (const refresh of ['if-stale', 'force', 'force'] as const) {
    const snapshot = await registry.modelCatalog('offline', { refresh })
    expect(new Date(snapshot.observedAt).toISOString()).toBe(snapshot.observedAt)
    snapshots.push({ ...snapshot, observedAt: '<now>' })
    adapter.rows = refresh === 'force' ? [model, { ...model, id: 'fixture-2' }] : [model]
  }
  const report = { snapshots, calls: adapter.calls, invalid: await invalid(), bytes: await bytes() }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
