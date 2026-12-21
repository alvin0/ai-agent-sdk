import { expect, it } from 'vitest'
import type { ObservationEvent } from '@alvin0/ai-agent-sdk-core'
import { createObservability } from '@alvin0/ai-agent-sdk-core/observability'
import fixture from '../fixtures/parity/observation/bus-checkpoint.json'

it('replays the TypeScript durable checkpoint, export, and shutdown', async () => {
  const calls: string[][] = []
  const bus = createObservability({
    mode: 'reliable',
    exporters: [{
      requirement: 'required', boundary: 'local-durable',
      exporter: {
        id: 'fixture', supportedBoundaries: ['local-durable'],
        stage(item) { calls.push(['stage', item.eventId]) },
        async export(batch) {
          calls.push(['export', ...batch.events.map(item => item.eventId)])
          return { batchId: batch.batchId, accepted: true, retryable: false }
        },
        async shutdown() { calls.push(['shutdown']) },
      },
    }],
  })
  const checkpoint = await bus.checkpoint(fixture.event as unknown as ObservationEvent)
  const shutdown = await bus.shutdown()
  expect({ checkpoint, shutdown, calls }).toEqual(fixture.outcome)
})
