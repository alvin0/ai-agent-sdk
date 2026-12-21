import { createRuntimeResource } from '../../../../packages/core/src/composition/delivery/resource.ts'
import { defineObservationExporter } from '../../../../packages/core/src/composition/exporter/definition.ts'
import { RuntimeObservationPort } from '../../../../packages/core/src/composition/observation/port.ts'
import { createRuntimePlatform } from '../../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../../packages/core/src/platform/resources.ts'
import { event } from '../../../unit/composition/delivery-fixtures.ts'

export async function observationPortScenario(): Promise<unknown> {
  const platform = createRuntimePlatform()
  const resources = new RuntimeResources(platform)
  const resource = createRuntimeResource(undefined, platform)
  const calls: string[] = []
  const exporter = defineObservationExporter({
    id: 'parity', supportedBoundaries: ['local-durable'],
    stage() { calls.push('stage') },
    async export(batch) {
      calls.push('export')
      return { batchId: batch.id, acceptedEventIds: batch.events.map(row => row.eventId), acceptedRunIds: [] }
    },
  })
  const port = new RuntimeObservationPort(resource, [
    { exporter, ownership: 'borrowed', requirement: 'required', boundary: 'local-durable' },
  ], { platform, resources }, {
    mode: 'reliable',
    processors: [{
      id: 'parity',
      transform(input) {
        calls.push('transform')
        if (input.sequence === 1) return { ...input, sequence: 100 }
        return { ...input, data: { ...input.data, processed: true } }
      },
    }],
  })
  const receipt = ({ eventId: _eventId, ...result }: ReturnType<typeof port.capture>) => result
  try {
    const rejected = receipt(port.capture(event('parity', 1)))
    const delivered = receipt(await port.checkpoint(event('parity', 2)))
    const { events } = port.diagnostics()
    port.seal()
    const closed = receipt(port.capture(event('parity', 3)))
    const { state, processorFailures, exported, lastFailure } = port.health()
    return { rejected, delivered, closed, calls, events: events.map(row => row.data),
      health: { state, processorFailures, exported, lastFailure } }
  } finally {
    resources.close()
  }
}
