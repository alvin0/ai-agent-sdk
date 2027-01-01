import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'provider_catalog.json')

function provider(discoverModels: () => Promise<{ id: string }[]>) {
  return createHttpProvider({
    displayName: 'Discovery',
    protocol: openAiResponsesProtocol,
    baseUrl: 'https://example.invalid',
    auth: { kind: 'none' },
    catalogTtlMs: 100, catalogStaleTtlMs: 200, catalogFailureBackoffMs: 50,
    discoverModels,
  })
}

async function freshness() {
  let calls = 0
  const catalog = provider(async () => {
    calls++
    if (calls > 1 && calls < 4) throw new Error('unavailable')
    return [{ id: 'model-' + calls }]
  })
  let now = 0
  const clock = vi.spyOn(Date, 'now').mockImplementation(() => now)
  try {
    const history = []
    for (now of [0, 99, 100, 149, 290, 300, 340]) {
      const models = await catalog.listModels('fixture')
      history.push({ now, calls, ids: models.map(model => model.id) })
    }
    return history
  } finally {
    clock.mockRestore()
  }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { promise, resolve }
}

async function overlapping(abort: boolean) {
  const pending = deferred<{ id: string }[]>()
  const started = deferred<void>()
  const stop = new AbortController()
  let calls = 0
  const catalog = provider(async () => {
    if (++calls > 1) return [{ id: 'second' }]
    started.resolve()
    return pending.promise
  })
  const leader = catalog.listModels('fixture', stop.signal)
    .then(models => models.map(model => model.id), error => error === stop.signal.reason ? 'stopped' : 'error')
  await started.promise
  const follower = catalog.listModels('fixture')
  if (abort) stop.abort(new Error('stopped'))
  else pending.resolve([{ id: 'first' }])
  const initial = await leader
  const followed = (await follower).map(model => model.id)
  pending.resolve([])
  return { initial, followed, calls }
}

it('shares catalog reads, retries after leader cancellation and bounds stale answers during backoff', async () => {
  const report = { history: await freshness(), shared: await overlapping(false), takeover: await overlapping(true) }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
