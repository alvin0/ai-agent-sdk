import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { trace, type Meter, type Tracer } from '@opentelemetry/api'
import { createCoreSpan, type ObservationEvent } from '@alvin0/ai-agent-sdk-core'
import { createObservability, MemoryObservationExporter } from '@alvin0/ai-agent-sdk-core/observability'
import { createOpenTelemetryBridge } from '@alvin0/ai-agent-sdk-observability-otel'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(file, 'observation_bus.json')
const at = '2026-12-04T03:00:00.000Z'

function entry(sequence: number, priority: ObservationEvent['priority']): ObservationEvent {
  const input = { name: 'sdk.model.call', runId: 'run', startedAt: at, monotonicMs: 0 } as const
  return {
    schemaVersion: 1, eventId: String(sequence).padStart(32, '0'), sequence, name: input.name,
    phase: 'point', occurredAt: at, monotonicMs: sequence, priority,
    resource: { sdkName: 'ai-agent-sdk', sdkVersion: 'test', runtime: 'node' },
    correlation: createCoreSpan(input).correlation,
    data: { prompt: 'hello', authorization: 'fixture', count: sequence },
  }
}

function project(items: readonly ObservationEvent[]) {
  return items.map(({ priority, data, name }) => ({ priority, data, name }))
}

async function queued() {
  const memory = new MemoryObservationExporter()
  const bus = createObservability({
    maxQueueEvents: 2, maxQueueBytes: 1_000_000, content: 'metadata',
    exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
  })
  const statuses = (['verbose', 'normal', 'critical', 'critical', 'critical'] as const).map(
    (priority, i) => bus.capture(entry(i + 1, priority)).status,
  )
  const { droppedVerbose, droppedNormal, criticalRejected, queuedEvents } = bus.health()
  const { complete, exportedEvents, pendingEvents } = await bus.flush()
  await bus.shutdown()
  const closed = bus.capture(entry(6, 'normal')).status
  return { statuses, droppedVerbose, droppedNormal, criticalRejected, queuedEvents, complete, exportedEvents,
    pendingEvents, closed, events: project(memory.events()) }
}

async function logging() {
  const memory = new MemoryObservationExporter()
  const bus = createObservability({ minimumLogLevel: 'info',
    exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }] })
  const logger = bus.logger({ fields: { subsystem: 'provider' } })
  logger.debug('filtered')
  logger.child({ operation: 'catalog' }).info('ready', { authorization: 'fixture' })
  logger.error('failed', { code: 'CATALOG_FAILED' })
  await bus.shutdown()
  return project(memory.events())
}

async function tracing() {
  const calls: unknown[] = []
  let next = 0
  const tracer = {
    startSpan(name: string, opts: { root: boolean; startTime: Date },
      parent: Parameters<typeof trace.getSpanContext>[0]) {
      const index = ++next
      calls.push(['start', name, opts.root, opts.startTime, trace.getSpanContext(parent)?.spanId ?? null])
      return {
        spanContext: () => ({ traceId: 'a'.repeat(32), spanId: String(index).padStart(16, '0'), traceFlags: 1 }),
        setStatus(status: unknown) { calls.push(['status', index, status]) },
        end(time?: Date) { calls.push(['end', index, time ?? null]) },
      }
    },
  } as unknown as Tracer
  const meter = { createHistogram: () => ({}), createCounter: () => ({}) } as unknown as Meter
  const bridge = createOpenTelemetryBridge({ tracer, meter })
  const input = { name: 'sdk.agent.run', runId: 'run', startedAt: at, monotonicMs: 0 } as const
  const root = bridge.openSpan(input)
  const child = bridge.openSpan({ ...input, name: 'sdk.model.call', parent: root.correlation })
  child.end('error', at, 1)
  child.end('success', at, 1)
  root.end('success', at, 1)
  await Promise.resolve()
  return { calls, parents: [root.traceparent, child.traceparent] }
}

it('compares priority eviction, flush, shutdown, metadata, scoped logging and trace order', async () => {
  const report = JSON.parse(JSON.stringify({ queue: await queued(), logs: await logging(), spans: await tracing() }))
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
