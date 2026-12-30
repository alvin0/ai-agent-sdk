import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createCoreSpan, type ObservationEvent } from '@alvin0/ai-agent-sdk-core'
import { createObservability, type ObservationExporter } from '@alvin0/ai-agent-sdk-core/observability'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(file, 'export_drain.json')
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

type Action = 'ok' | 'fail' | 'block'
function sink(id: string, actions: Action[], calls: unknown[]): ObservationExporter {
  return {
    id, supportedBoundaries: ['none', 'local-durable'],
    async export({ batchId, events }) {
      calls.push([id, events.map(e => e.name === 'sdk.observer.failure' ? 'error' : e.sequence)])
      const action = actions.shift()
      if (action === 'block') return await new Promise(() => {})
      if (action === 'fail') throw new Error('unavailable')
      return { batchId, accepted: true, retryable: false }
    },
    async shutdown() { calls.push(['shutdown', id]) },
  }
}

function registration(exporter: ObservationExporter, required: boolean) {
  return required
    ? { exporter, requirement: 'required', boundary: 'local-durable' } as const
    : { exporter, requirement: 'best-effort', boundary: 'none' } as const
}

async function deadline(shutdown: boolean) {
  const calls: unknown[] = []
  const exporter = sink('slow', ['ok', 'block'], calls)
  const bus = createObservability({ mode: 'reliable', exporters: [registration(exporter, true)],
    maxBatchEvents: 1, shutdownTimeoutMs: 40, flushTimeoutMs: 40 })
  bus.capture(entry(1, 'critical'))
  bus.capture(entry(2, 'critical'))
  const result = await (shutdown ? bus.shutdown() : bus.flush())
  const { flushTimeouts, exporterFailures } = bus.health()
  const close = await bus.shutdown()
  expect(await bus.shutdown()).toEqual(close)
  let message
  try { await bus.flush() } catch (error) { message = (error as Error).message }
  return { result, flushTimeouts, exporterFailures, close, message, calls }
}

async function multiple() {
  const calls: unknown[] = []
  const exporters = [registration(sink('primary', ['fail'], calls), true),
    registration(sink('mirror', ['fail'], calls), false)]
  const bus = createObservability({ mode: 'reliable', exporters })
  const first = await bus.checkpoint(entry(1, 'critical'))
  const second = await bus.checkpoint(entry(2, 'critical'))
  const close = await bus.shutdown()
  return { first, second, calls, close }
}

async function background() {
  const calls: unknown[] = []
  const exporter = sink('automatic', ['fail', 'ok'], calls)
  const bus = createObservability({ maxBatchEvents: 2, exporters: [registration(exporter, false)] })
  bus.capture(entry(1, 'normal'))
  await new Promise(resolve => setTimeout(resolve, 1))
  const below = calls.length
  bus.capture(entry(2, 'normal'))
  await new Promise(resolve => setTimeout(resolve, 10))
  const tentative = bus.health().exporterFailures
  await expect.poll(() => bus.health().exported, { timeout: 3000 }).toBe(2)
  const close = await bus.shutdown()
  return { below, tentative, calls, close }
}

it('compares deadlines, required checkpoints, dropped best effort deliveries and automatic retries', async () => {
  const report = {
    flush: await deadline(false), shutdown: await deadline(true),
    multiple: await multiple(), background: await background(),
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
