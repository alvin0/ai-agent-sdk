import { expect, it, vi } from 'vitest'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { DeliveryStaging } from '../../../packages/core/src/composition/delivery/staging.ts'
import { createRunTerminalRecord } from '../../../packages/core/src/composition/delivery/terminal.ts'
import { defineObservationExporter } from '../../../packages/core/src/composition/exporter/definition.ts'
import type { ObservationDeliveryBatch } from '../../../packages/core/src/composition/exporter/delivery-types.ts'
import { DeliveryQueueScheduler } from '../../../packages/core/src/composition/queue/scheduler.ts'
import { DeliveryQueueStore } from '../../../packages/core/src/composition/queue/store.ts'
import { event, ledgerReport } from './delivery-fixtures.ts'

it('settles matching acknowledgment kinds and tolerates repeated acceptance on a retry', async () => {
  const id = 'a'.repeat(32)
  const batches: ObservationDeliveryBatch[] = []
  const exporter = defineObservationExporter({
    id: 'partial', supportedBoundaries: ['local-durable'], async export(batch) {
      batches.push(batch)
      return { batchId: batch.id, acceptedEventIds: [id], acceptedRunIds: batches.length === 1 ? [] : [id] }
    },
  })
  const registrations = [
    { exporter, requirement: 'required', ownership: 'borrowed', boundary: 'local-durable' },
  ] as const
  const platform = createRuntimePlatform()
  const resources = new RuntimeResources(platform)
  const resource = createRuntimeResource(undefined, platform)
  const store = new DeliveryQueueStore(resource, new DeliveryStaging(registrations, vi.fn()))
  const scheduler = new DeliveryQueueScheduler(store, resource, registrations, resources)
  try {
    store.admitEvent({ ...event(id), eventId: id })
    const terminal = store.admitRunRecord(createRunTerminalRecord(await ledgerReport(id))).entry!
    const first = await scheduler.flush(platform.monotonicNow() + 10_000)
    expect(first).toMatchObject({ pendingRequired: 1, pendingItems: 1, requiredComplete: false })
    expect(store.activeEntries()).toEqual([terminal])
    const last = await scheduler.flush(platform.monotonicNow() + 10_000)
    expect(last).toMatchObject({ pendingRequired: 0, pendingItems: 0, complete: true })
    expect(batches[1]).toBe(batches[0])
    expect(store.activeEntries()).toEqual([])
  } finally {
    scheduler.seal()
    resources.close()
  }
})
