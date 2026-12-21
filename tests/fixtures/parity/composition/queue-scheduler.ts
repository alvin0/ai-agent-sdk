import { createRuntimePlatform } from '../../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../../packages/core/src/platform/resources.ts'
import { createRuntimeResource } from '../../../../packages/core/src/composition/delivery/resource.ts'
import { DeliveryStaging } from '../../../../packages/core/src/composition/delivery/staging.ts'
import { defineObservationExporter } from '../../../../packages/core/src/composition/exporter/definition.ts'
import { DeliveryQueueStore } from '../../../../packages/core/src/composition/queue/store.ts'
import { DeliveryQueueScheduler } from '../../../../packages/core/src/composition/queue/scheduler.ts'
import { event } from '../../../unit/composition/delivery-fixtures.ts'

export async function queueSchedulerScenario(): Promise<Record<string, unknown>> {
  let next = 0
  const platform = { ...createRuntimePlatform(), monotonicNow: () => 20, wallNow: () => 1_000,
    randomHex: () => (++next).toString(16).padStart(32, '0') }
  const resources = new RuntimeResources(platform)
  const resource = createRuntimeResource(undefined, platform)
  const seen: string[][] = []
  const batches: unknown[] = []
  const registrations = [{
    requirement: 'required' as const, ownership: 'borrowed' as const, boundary: 'local-durable' as const,
    exporter: defineObservationExporter({
      id: 'fixture', supportedBoundaries: ['local-durable'],
      async export(batch) {
        batches.push(batch)
        const ids = batch.events.map(item => item.eventId)
        seen.push(ids)
        return { batchId: batch.id, acceptedEventIds: seen.length === 1 ? ids.slice(0, 1) : ids, acceptedRunIds: [] }
      },
    }),
  }]
  const store = new DeliveryQueueStore(resource, new DeliveryStaging(registrations, () => undefined), { maxBatchEvents: 2 })
  const scheduler = new DeliveryQueueScheduler(store, resource, registrations, resources)
  try {
    for (let sequence = 1; sequence <= 3; sequence++) {
      store.admitEvent({ ...event('queue-parity', sequence), eventId: String(sequence).padStart(32, '0') })
    }
    const expired = await scheduler.flush(20)
    const first = await scheduler.flush(100)
    const second = await scheduler.flush(100)
    scheduler.seal()
    const closed = await scheduler.flush(100)
    const steps = [expired, first, second, closed].map(({ batches, ...summary }) => ({ ...summary,
      batchStatuses: batches.map(batch => batch.exporters.map(row => row.delivery.status)) }))
    return { steps, seen, sameRetry: batches[0] === batches[2], health: scheduler.health() }
  } finally { resources.close() }
}
