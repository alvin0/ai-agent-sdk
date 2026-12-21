import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { DeliveryAttempt } from '../../../packages/core/src/composition/delivery/attempt.ts'
import { createDeliveryBatch } from '../../../packages/core/src/composition/delivery/batch.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { defineObservationExporter } from '../../../packages/core/src/composition/exporter/definition.ts'
import { event } from './delivery-fixtures.ts'
import { deferred } from './exporter-fixtures.ts'

it('replays sealing an attempt during an unresolved export', async () => {
  const events = ['00000000000000000000000000000001']
  const boundary = 'local-durable' as const
  const platform = { ...createRuntimePlatform(), monotonicNow: () => 0 }
  const resources = new RuntimeResources(platform)
  const batch = createDeliveryBatch(createRuntimeResource(undefined, platform), {
    events: events.map(eventId => ({ ...event(), eventId })), records: [],
  }, platform)
  const entered = deferred<AbortSignal>()
  const attempt = new DeliveryAttempt(batch, {
    boundary, ownership: 'borrowed', requirement: 'required',
    exporter: defineObservationExporter({
      id: 'seal-fixture', supportedBoundaries: [boundary],
      export(_batch, signal) {
        entered.resolve(signal)
        return new Promise(() => {})
      },
    }),
  }, resources)
  try {
    const current = attempt.current()
    const pending = attempt.send(1000)
    const shared = pending === attempt.send(1000)
    const signal = await entered.promise
    attempt.seal()
    const settled = await pending
    const closed = await attempt.send(1000)
    const recording = { boundary, events, current, shared, aborted: signal.aborted, settled, closed }
    const fixture = new URL('../../fixtures/parity/composition/delivery-seal.json', import.meta.url)
    expect(recording).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally { resources.close() }
})
