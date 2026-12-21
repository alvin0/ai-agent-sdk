import { createRuntimePlatform } from '../../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../../packages/core/src/platform/resources.ts'
import { DeliveryCheckpoint } from '../../../../packages/core/src/composition/delivery/checkpoint.ts'
import { createRuntimeResource } from '../../../../packages/core/src/composition/delivery/resource.ts'
import { createDeliveryBatch } from '../../../../packages/core/src/composition/delivery/batch.ts'
import { defineObservationExporter } from '../../../../packages/core/src/composition/exporter/definition.ts'
import { DeliveryStaging, type StagingFailure } from '../../../../packages/core/src/composition/delivery/staging.ts'
import { event } from '../../../unit/composition/delivery-fixtures.ts'

export async function replayDeliverySchedule() {
  const seed = 29
  let random = seed
  const platform = { ...createRuntimePlatform(), monotonicNow: () => 0, randomHex: () => 'a'.repeat(32) }
  const resources = new RuntimeResources(platform)
  const resource = createRuntimeResource({ serviceName: 'parity', attributes: { versions: [1, { active: true }] } }, platform)
  const events = Array.from({ length: 4 }, (_, i) => ({
    ...event('sample', i + 1), eventId: String(i + 1).padStart(32, '0'),
  }))
  const batch = createDeliveryBatch(resource, { events, records: [] }, platform)
  const staged: string[] = [], failures: StagingFailure[] = []
  const calls: { index: number; ids: string[] }[] = []
  const registrations = [0, 1].map(index => ({
    ownership: 'borrowed' as const,
    requirement: index === 0 ? 'required' as const : 'best-effort' as const,
    boundary: 'local-durable' as const,
    exporter: defineObservationExporter({
      id: `exporter-${index}`, supportedBoundaries: ['local-durable'],
      stage(item) {
        staged.push(`${index}:${'eventId' in item ? item.eventId : item.runId}`)
        if (index === 0) throw new Error('fixture stage failure')
      },
      async export(current) {
        const ids = current.events.filter(() => {
          random = (Math.imul(random, 1664525) + 1013904223) >>> 0
          return random % 3 !== 0
        }).map(value => value.eventId)
        calls.push({ index, ids })
        return { batchId: current.id, acceptedEventIds: ids, acceptedRunIds: [] }
      },
    }),
  }))
  const checkpoint = new DeliveryCheckpoint(batch, registrations, resources)
  const staging = new DeliveryStaging(registrations, failure => failures.push(failure))
  try {
    for (const first of batch.events.slice(0, 1)) staging.stage(first)
    staging.seal()
    for (const second of batch.events.slice(1, 2)) staging.stage(second)
    const schedule = [[1], [], [0], [], []]
    const reports = []
    for (const [step, deferred] of schedule.entries()) {
      if (step === schedule.length - 1) checkpoint.seal()
      reports.push(await checkpoint.run(1000, undefined, index => deferred.includes(index)))
    }
    return { seed, schedule, events: batch.events.map(item => item.eventId), resource, staged, failures, calls, reports }
  } finally { resources.close() }
}
