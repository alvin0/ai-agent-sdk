// 0.1.19 drops four retries here. A pending batch must survive expiry between eligibility and timer setup.
import { expect, it, vi } from 'vitest'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { DeliveryStaging } from '../../../packages/core/src/composition/delivery/staging.ts'
import { defineObservationExporter } from '../../../packages/core/src/composition/exporter/definition.ts'
import { DeliveryQueueStore } from '../../../packages/core/src/composition/queue/store.ts'
import { DeliveryQueueScheduler } from '../../../packages/core/src/composition/queue/scheduler.ts'
import { event } from './delivery-fixtures.ts'

function crossing(cut: number) {
  let retrying = false, reads = 0, last = 0
  const clock = {
    ...createRuntimePlatform(),
    monotonicNow() {
      if (retrying) last = ++reads <= cut ? 249.95 : 250.1
      return last
    },
  }
  const calls: number[] = []
  const exporter = defineObservationExporter({
    id: 'optional',
    supportedBoundaries: ['local-durable'],
    async export(batch) {
      calls.push(last)
      if (calls.length === 1) throw new Error('paused')
      return {
        batchId: batch.id,
        acceptedEventIds: batch.events.map(value => value.eventId),
        acceptedRunIds: batch.runRecords.map(value => value.runId),
      }
    },
  })
  const resources = new RuntimeResources(clock), resource = createRuntimeResource(undefined, clock)
  const registrations = [
    { exporter, requirement: 'best-effort', ownership: 'borrowed', boundary: 'local-durable' },
  ] as const
  const staging = new DeliveryStaging(registrations, vi.fn())
  const store = new DeliveryQueueStore(resource, staging, { maxBatchEvents: 1 })
  const scheduler = new DeliveryQueueScheduler(store, resource, registrations, resources)
  return { calls, resources, store, scheduler, beginRetry: () => { retrying = true } }
}

it.each(Array.from({ length: 11 }, (_, cut) => cut))(
  'retains the exporter wake when the pause ends after clock read %i',
  async cut => {
    vi.useFakeTimers()
    const { calls, resources, store, scheduler, beginRetry } = crossing(cut)
    try {
      store.admitEvent(event('wake', 1))
      scheduler.requestDrain({ force: true })
      await vi.advanceTimersByTimeAsync(0)
      expect(calls).toEqual([0])
      expect(store.snapshot().queuedItems).toBe(1)
      expect(vi.getTimerCount()).toBe(1)
      beginRetry()
      await vi.advanceTimersByTimeAsync(280)
      expect(calls).toEqual([0, 250.1])
      expect(store.snapshot().queuedItems).toBe(0)
      expect(vi.getTimerCount()).toBe(0)
    } finally {
      scheduler.seal()
      resources.close()
      vi.useRealTimers()
    }
  },
)
