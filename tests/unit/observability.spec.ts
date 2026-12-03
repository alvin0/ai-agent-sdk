import { describe, expect, it, vi } from 'vitest'
import * as canonicalObservability from '@alvin0/ai-agent-sdk-core/observability'
import {
  createCoreSpan,
  createObservationRunScope,
  createOperationId,
  ModelAdapter,
  ModelRegistry,
  type JsonObject,
  type ObservationEvent,
  type ObservationPriority,
  type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import {
  MemoryObservationExporter,
  TestObservationExporter,
  createObservability,
  projectLog,
  projectMetrics,
  projectTrace,
  type ObservationBatch,
  type ObservationExporter,
} from '@alvin0/ai-agent-sdk-core/observability'

const resource = Object.freeze({
  sdkName: 'ai-agent-sdk' as const,
  sdkVersion: '0.1.0',
  runtime: 'unknown' as const,
})

function event(
  sequence: number,
  priority: ObservationPriority = 'critical',
  data: JsonObject = { status: 'success' },
  runId = 'run-1',
): ObservationEvent {
  const scope = createObservationRunScope()
  return {
    schemaVersion: 1,
    eventId: createOperationId(),
    sequence,
    name: 'sdk.model.call',
    phase: sequence % 2 === 0 ? 'end' : 'start',
    occurredAt: new Date().toISOString(),
    monotonicMs: scope.monotonicMs(),
    priority,
    resource,
    correlation: createCoreSpan({
      name: 'sdk.model.call', runId, startedAt: new Date().toISOString(), monotonicMs: 0,
    }).correlation,
    data,
  }
}

async function drain(stream: AsyncIterable<StreamChunk>): Promise<StreamChunk[]> {
  const chunks: StreamChunk[] = []
  for await (const chunk of stream) chunks.push(chunk)
  return chunks
}

describe('Universal observation bus', () => {
  it('keeps the compatibility bridge on the exact core-owned runtime values', () => {
    expect(createObservability).toBe(canonicalObservability.createObservability)
    expect(MemoryObservationExporter).toBe(canonicalObservability.MemoryObservationExporter)
    expect(TestObservationExporter).toBe(canonicalObservability.TestObservationExporter)
    expect(projectLog).toBe(canonicalObservability.projectLog)
    expect(projectMetrics).toBe(canonicalObservability.projectMetrics)
    expect(projectTrace).toBe(canonicalObservability.projectTrace)
  })
  it('captures, batches, exports, and reports healthy delivery', async () => {
    const memory = new MemoryObservationExporter()
    const observation = createObservability({
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
    })
    expect(observation.capture(event(1))).toMatchObject({ status: 'accepted', durable: false, boundary: 'none' })
    expect(observation.health()).toMatchObject({ state: 'healthy', queuedEvents: 1, accepted: 1 })
    await expect(observation.flush()).resolves.toEqual({
      complete: true, exportedEvents: 1, pendingEvents: 0, rejectedCritical: 0, timedOut: false,
    })
    expect(memory.events()).toHaveLength(1)
    expect(observation.health()).toMatchObject({ state: 'healthy', queuedEvents: 0, exported: 1 })
  })

  it('rejects false durability and invalid mode registrations at construction', () => {
    const memory = new MemoryObservationExporter()
    expect(() => createObservability({ mode: 'reliable' })).toThrow(/durable required exporter/i)
    expect(() => createObservability({
      mode: 'reliable',
      exporters: [{ exporter: memory, requirement: 'required', boundary: 'local-durable' }],
    })).toThrow(/does not support local-durable/i)
    expect(() => createObservability({
      exporters: [{ exporter: memory, requirement: 'required', boundary: 'none' }],
    })).toThrow(/operational.*best-effort/i)
    expect(() => createObservability({ content: 'unsafe' as never })).toThrow(/content policy/i)
    expect(() => createObservability({ minimumLogLevel: 'everything' as never })).toThrow(/log level/i)
  })

  it('runs processors in order but forbids them from rewriting correlation envelopes', async () => {
    const memory = new MemoryObservationExporter()
    const order: string[] = []
    const observation = createObservability({
      processors: [
        { id: 'first', transform: source => { order.push('first'); return { ...source, data: { first: true } } } },
        { id: 'second', transform: source => { order.push('second'); return { ...source, data: { ...source.data, second: true } } } },
      ],
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
    })
    observation.capture(event(1))
    await observation.flush()
    expect(order).toEqual(['first', 'second'])
    expect(memory.events()[0]?.data).toEqual({ first: true, second: true })

    const invalid = createObservability({ processors: [{
      id: 'rewrites-envelope',
      transform: source => ({ ...source, eventId: createOperationId() }),
    }] })
    expect(invalid.capture(event(1))).toMatchObject({ status: 'rejected', reason: 'processor-failed' })
  })

  it('checkpoints every prior critical event through the required boundary', async () => {
    const durable = new TestObservationExporter({ supportedBoundaries: ['local-durable'] })
    const observation = createObservability({
      mode: 'reliable',
      exporters: [{ exporter: durable, requirement: 'required', boundary: 'local-durable' }],
    })
    observation.capture(event(1))
    const terminal = event(2)
    await expect(observation.checkpoint(terminal)).resolves.toMatchObject({
      eventId: terminal.eventId, status: 'accepted', durable: true, boundary: 'local-durable',
    })
    expect(durable.exported.flatMap(batch => batch.events).map(item => item.sequence)).toEqual([1, 2])
    expect(observation.health().queuedEvents).toBe(0)
  })

  it('starts exporter staging during capture and waits for it at checkpoint export', async () => {
    let release!: () => void
    const committed = new Promise<void>(resolve => { release = resolve })
    const stage = vi.fn(() => committed)
    const exporter: ObservationExporter = {
      id: 'staged-local',
      supportedBoundaries: ['local-durable'],
      stage,
      async export(batch) {
        await committed
        return { batchId: batch.batchId, accepted: true, retryable: false }
      },
    }
    const observation = createObservability({
      mode: 'reliable',
      exporters: [{ exporter, requirement: 'required', boundary: 'local-durable' }],
    })
    observation.capture(event(1))
    expect(stage).toHaveBeenCalledTimes(1)
    const pending = observation.checkpoint(event(2))
    expect(stage).toHaveBeenCalledTimes(2)
    release()
    await expect(pending).resolves.toMatchObject({ durable: true, boundary: 'local-durable' })
  })

  it('does not let a best-effort exporter block a required checkpoint', async () => {
    const durable = new TestObservationExporter({ id: 'durable', supportedBoundaries: ['local-durable'] })
    const broken = new TestObservationExporter({ id: 'broken', failExports: 1, retryable: false })
    const observation = createObservability({
      mode: 'audit',
      exporters: [
        { exporter: durable, requirement: 'required', boundary: 'local-durable' },
        { exporter: broken, requirement: 'best-effort', boundary: 'none' },
      ],
    })
    await expect(observation.checkpoint(event(1))).resolves.toMatchObject({ status: 'accepted', durable: true })
    expect(observation.health()).toMatchObject({ state: 'degraded', exporterFailures: 1 })
  })

  it('fails a checkpoint honestly when its required exporter fails', async () => {
    const broken = new TestObservationExporter({
      supportedBoundaries: ['remote-acknowledged'], failExports: 1,
    })
    const observation = createObservability({
      mode: 'audit',
      exporters: [{ exporter: broken, requirement: 'required', boundary: 'remote-acknowledged' }],
    })
    await expect(observation.checkpoint(event(1))).resolves.toMatchObject({
      status: 'rejected', durable: false, reason: 'exporter-unavailable',
    })
    expect(observation.health()).toMatchObject({ state: 'failed', exporterFailures: 1, queuedEvents: 2 })
  })

  it('preserves reliable results and fails audit only after finalizing the same report', async () => {
    const makeCall = (mode: 'reliable' | 'audit') => {
      let dispatches = 0
      const exporter = new TestObservationExporter({
        supportedBoundaries: ['local-durable'], failExports: 1,
      })
      const observation = createObservability({
        mode,
        exporters: [{ exporter, requirement: 'required', boundary: 'local-durable' }],
      })
      class SuccessfulAdapter extends ModelAdapter {
        stream(): AsyncIterable<StreamChunk> {
          dispatches++
          return (async function* () {
            yield { type: 'usage', usage: { inputTokens: 2, outputTokens: 1 } }
            yield { type: 'finish', reason: { kind: 'stop' } }
          })()
        }
      }
      const registry = new ModelRegistry({ observation })
      registry.registerAdapter(['observed'], new SuccessfulAdapter())
      const handle = registry.stream({ provider: 'observed', model: 'm', messages: [] })
      return { handle, dispatches: () => dispatches }
    }

    const reliable = makeCall('reliable')
    await expect(drain(reliable.handle)).resolves.toEqual(expect.arrayContaining([
      expect.objectContaining({ type: 'finish', reason: { kind: 'stop' } }),
    ]))
    expect(reliable.dispatches()).toBe(1)
    expect(await reliable.handle.report).toMatchObject({ status: 'success', delivery: { complete: false } })

    const audit = makeCall('audit')
    let recovered: unknown
    try { await drain(audit.handle) } catch (error) {
      expect(error).toMatchObject({ code: 'OBSERVABILITY_AUDIT_UNAVAILABLE' })
      recovered = (error as { report?: unknown }).report
    }
    expect(audit.dispatches()).toBe(1)
    expect(recovered).toBe(await audit.handle.report)
    expect(recovered).toMatchObject({ status: 'success', delivery: { complete: false } })
  })

  it('evicts verbose then normal events and never evicts critical events', () => {
    // Only a bus with an exporter retains a queue for capacity to act on.
    const observation = createObservability({ maxQueueEvents: 2, maxQueueBytes: 1_000_000,
      exporters: [{ exporter: new MemoryObservationExporter(), requirement: 'best-effort', boundary: 'none' }] })
    observation.capture(event(1, 'verbose'))
    observation.capture(event(2, 'normal'))
    observation.capture(event(3, 'critical'))
    expect(observation.health()).toMatchObject({ droppedVerbose: 1, queuedEvents: 2 })
    observation.capture(event(4, 'critical'))
    expect(observation.health()).toMatchObject({ droppedNormal: 1, queuedEvents: 2 })
    expect(observation.capture(event(5, 'critical'))).toMatchObject({ status: 'rejected', reason: 'capacity' })
    expect(observation.health()).toMatchObject({ state: 'failed', criticalRejected: 1, queuedEvents: 2 })
  })

  it('preserves FIFO under both event and byte limits across projected windows', async () => {
    const sizes: number[] = []
    const delivered: number[] = []
    const exporter: ObservationExporter = {
      id: 'windows',
      async export(batch) {
        sizes.push(batch.events.length)
        delivered.push(...batch.events.map(entry => entry.sequence))
        return { batchId: batch.batchId, accepted: true, retryable: false }
      },
    }
    const observation = createObservability({ maxBatchEvents: 300, maxBatchBytes: 320_000,
      exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }] })
    const sequences = Array.from({ length: 377 }, (_, index) => index + 1)
    for (const sequence of sequences) observation.capture(event(sequence))
    await expect(observation.flush()).resolves.toMatchObject({ complete: true, exportedEvents: 377 })
    expect(sizes).toEqual([300, 77])
    expect(delivered).toEqual(sequences)
    await observation.shutdown()
  })

  it('honors both admissions when reading an exporter id captures another event', async () => {
    const delivered: number[] = []
    let onId: (() => void) | undefined
    const exporter: ObservationExporter = {
      get id() {
        const capture = onId
        onId = undefined
        capture?.()
        return 'reentrant'
      },
      async export(batch) {
        delivered.push(...batch.events.map(entry => entry.sequence))
        return { batchId: batch.batchId, accepted: true, retryable: false }
      },
    }
    const observation = createObservability({ maxQueueEvents: 1,
      exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }] })
    onId = () => { expect(observation.capture(event(2)).status).toBe('accepted') }
    expect(observation.capture(event(1)).status).toBe('accepted')
    expect(observation.health()).toMatchObject({ accepted: 2, queuedEvents: 2 })
    expect(observation.capture(event(3))).toMatchObject({ status: 'rejected', reason: 'capacity' })
    await expect(observation.flush()).resolves.toMatchObject({ complete: true, exportedEvents: 2, pendingEvents: 0 })
    expect(delivered).toEqual([2, 1])
  })

  it('contains a user processor failure and emits one protected health event', async () => {
    const memory = new MemoryObservationExporter()
    const process = vi.fn(() => { throw new Error('PRIVATE_PROCESSOR/BODY~SENTINEL%') })
    const observation = createObservability({
      processors: [{ id: 'broken', transform: process }],
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
    })
    expect(observation.capture(event(1))).toMatchObject({ status: 'rejected', reason: 'processor-failed' })
    await observation.flush()
    expect(process).toHaveBeenCalledTimes(1)
    expect(memory.events().map(item => item.name)).toEqual(['sdk.observer.failure'])
    expect(JSON.stringify(memory.events())).not.toContain('PRIVATE_PROCESSOR/BODY~SENTINEL%')
    expect(observation.health()).toMatchObject({ state: 'degraded', processorFailures: 1 })
  })

  it('redacts secrets, removes content, bounds hostile values, and runs privacy after user processors', async () => {
    const memory = new MemoryObservationExporter()
    const cyclic: Record<string, unknown> = {}
    cyclic.self = cyclic
    const processorInputs: unknown[] = []
    const observation = createObservability({
      content: 'none',
      processors: [{
        id: 'tries-to-reintroduce-secret',
        transform: source => {
          processorInputs.push(source.data)
          return { ...source, data: { ...source.data, access_token: 'processor-secret' } }
        },
      }],
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
    })
    const unsafe = event(1, 'critical', {
      prompt: 'private prompt',
      authorization: 'Bearer secret',
      headers: { authorization: 'secret', 'content-type': 'application/json', 'x-private': 'hidden' },
      cycle: cyclic,
      error: new Error('authorization: Bearer raw-error-secret'),
    } as unknown as JsonObject)
    observation.capture(unsafe)
    await observation.flush()
    const serialized = JSON.stringify(memory.events())
    expect(serialized).not.toContain('private prompt')
    expect(serialized).not.toContain('Bearer secret')
    expect(serialized).not.toContain('processor-secret')
    expect(serialized).not.toContain('raw-error-secret')
    expect(serialized).toContain('[REDACTED]')
    expect(serialized).toContain('[Circular]')
    expect(serialized).not.toContain('.spec.ts')
    expect(processorInputs).toEqual([expect.objectContaining({ authorization: '[REDACTED]' })])
    expect(processorInputs[0]).not.toHaveProperty('prompt')
  })

  it('rejects hostile schemas and events that cannot fit one configured batch', () => {
    const observation = createObservability({ maxBatchBytes: 200 })
    const hostile = Object.create(null) as Record<string, unknown>
    Object.defineProperty(hostile, 'schemaVersion', { get() { throw new Error('hostile getter') } })
    expect(() => observation.capture(hostile as unknown as ObservationEvent)).not.toThrow()
    expect(observation.health()).toMatchObject({ state: 'degraded', processorFailures: 1 })
    expect(observation.capture(event(1))).toMatchObject({ status: 'rejected', reason: 'capacity' })
  })

  it('supports metadata and explicit redacted content policies', async () => {
    const metadata = new MemoryObservationExporter('metadata')
    const metadataBus = createObservability({
      content: 'metadata', exporters: [{ exporter: metadata, requirement: 'best-effort', boundary: 'none' }],
    })
    metadataBus.capture(event(1, 'normal', { prompt: '12345' }))
    await metadataBus.flush()
    expect(metadata.events()[0]?.data.prompt).toEqual({ kind: 'string', length: 5 })

    const redacted = new MemoryObservationExporter('redacted')
    const redactedBus = createObservability({
      content: 'redacted',
      redactors: [{ id: 'digits', redact: value => value.replaceAll(/\d/g, '#') }],
      exporters: [{ exporter: redacted, requirement: 'best-effort', boundary: 'none' }],
    })
    redactedBus.capture(event(1, 'normal', { prompt: 'account 12345' }))
    await redactedBus.flush()
    expect(redacted.events()[0]?.data.prompt).toBe('account #####')
  })

  it('creates scoped correlated logs with level priorities and immutable child fields', async () => {
    const memory = new MemoryObservationExporter()
    const observation = createObservability({
      minimumLogLevel: 'info',
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
    })
    const logger = observation.logger({ fields: { subsystem: 'provider' } })
    logger.debug('not retained')
    logger.child({ operation: 'catalog' }).info('catalog ready', { authorization: 'secret' })
    logger.error('catalog failed', { code: 'CATALOG_FAILED' })
    await observation.flush()
    const logs = memory.events()
    expect(logs.map(item => [item.data.level, item.priority])).toEqual([
      ['info', 'normal'], ['error', 'critical'],
    ])
    expect(logs[0]?.data.fields).toEqual({ subsystem: 'provider', operation: 'catalog', authorization: '[REDACTED]' })
    expect(projectLog(logs[0]!)?.traceId).toBe(logs[0]?.correlation.traceId)
  })

  it('times out an exporter that ignores AbortSignal without losing health evidence', async () => {
    const stuck: ObservationExporter = {
      id: 'stuck', supportedBoundaries: ['none'],
      export: () => new Promise(() => {}),
    }
    const observation = createObservability({
      flushTimeoutMs: 10,
      exporters: [{ exporter: stuck, requirement: 'best-effort', boundary: 'none' }],
    })
    observation.capture(event(1))
    await expect(observation.flush()).resolves.toMatchObject({ complete: false, timedOut: true })
    expect(observation.health()).toMatchObject({ state: 'failed', exporterFailures: 1, flushTimeouts: 1 })
  })

  it('shuts exporters down in reverse order and makes shutdown idempotent', async () => {
    const order: string[] = []
    const exporter = (id: string): ObservationExporter => ({
      id, supportedBoundaries: ['none'],
      export: batch => Promise.resolve({ batchId: batch.batchId, accepted: true, retryable: false }),
      shutdown: () => { order.push(id); return Promise.resolve() },
    })
    const observation = createObservability({ exporters: [
      { exporter: exporter('one'), requirement: 'best-effort', boundary: 'none' },
      { exporter: exporter('two'), requirement: 'best-effort', boundary: 'none' },
    ] })
    observation.capture(event(1))
    const first = observation.shutdown()
    const second = observation.shutdown()
    expect(second).toBe(first)
    await first
    expect(order).toEqual(['two', 'one'])
    expect(observation.health().state).toBe('closed')
    expect(observation.capture(event(2))).toMatchObject({ status: 'rejected', reason: 'closed' })
    expect(() => observation.flush()).toThrow(/closed/i)
  })

  it('falls back from invalid tracing backends and records degraded health', () => {
    const observation = createObservability({ openSpan: () => ({}) as never })
    const span = observation.openSpan({
      name: 'sdk.model.call', runId: 'run', startedAt: new Date().toISOString(), monotonicMs: 0,
    })
    expect(span.correlation.traceId).toMatch(/^[0-9a-f]{32}$/)
    expect(observation.health()).toMatchObject({ state: 'degraded', processorFailures: 1 })
  })

  it('projects traces and bounded-cardinality metrics without IDs, models, tools, or URLs', () => {
    const terminal = event(2, 'critical', {
      provider: 'openai', model: 'secret-model', toolName: 'sensitive-tool', origin: 'https://private.invalid',
      operation: 'generate', status: 'success', durationMs: 12,
      usageReport: { coverage: 'complete', reported: { inputTokens: 3, outputTokens: 2 } },
    })
    expect(projectTrace(terminal)).toMatchObject({ name: 'sdk.model.call', phase: 'end', durationMs: 12 })
    const serialized = JSON.stringify(projectMetrics(terminal))
    expect(serialized).toContain('ai_agent_sdk.token.usage')
    expect(serialized).toContain('openai')
    expect(serialized).not.toContain('secret-model')
    expect(serialized).not.toContain('sensitive-tool')
    expect(serialized).not.toContain('private.invalid')
    expect(serialized).not.toContain(terminal.correlation.traceId)
  })

  it('retains nothing without an exporter while counting every accepted event', () => {
    const observation = createObservability({ maxQueueEvents: 2 })
    for (let sequence = 1; sequence <= 5; sequence++) {
      expect(observation.capture(event(sequence, 'critical'))).toMatchObject({ status: 'accepted' })
    }
    expect(observation.health()).toMatchObject({ state: 'healthy', queuedEvents: 0, queuedBytes: 0,
      accepted: 5, criticalRejected: 0 })
  })

  it('exports a full batch in the background without an explicit flush', async () => {
    const memory = new MemoryObservationExporter()
    const observation = createObservability({ maxBatchEvents: 2,
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }] })
    observation.capture(event(1))
    await Promise.resolve()
    expect(memory.events()).toHaveLength(0)
    observation.capture(event(2))
    observation.capture(event(3))
    await vi.waitFor(() => expect(observation.health().queuedEvents).toBe(0))
    expect(memory.batches().map(batch => batch.events.length)).toEqual([2, 1])
    expect(observation.health()).toMatchObject({ state: 'healthy', exported: 3 })
  })

  it('backs off background export after a failed attempt instead of retrying per capture', async () => {
    const exportBatch = vi.fn(async () => { throw new Error('PRIVATE_EXPORT/BODY~SENTINEL%') })
    const exporter: ObservationExporter = { id: 'failing', supportedBoundaries: ['none'], export: exportBatch }
    const observation = createObservability({ maxBatchEvents: 1,
      exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }] })
    observation.capture(event(1))
    await vi.waitFor(() => expect(exportBatch).toHaveBeenCalledOnce())
    await new Promise(resolve => setTimeout(resolve, 20))
    // A background attempt is tentative: the event stays queued and health is untouched.
    expect(observation.health()).toMatchObject({ state: 'healthy', queuedEvents: 1, exporterFailures: 0 })
    for (let sequence = 2; sequence <= 20; sequence++) observation.capture(event(sequence))
    await new Promise(resolve => setTimeout(resolve, 20))
    expect(exportBatch).toHaveBeenCalledOnce()
    expect(observation.health()).toMatchObject({ queuedEvents: 20, exporterFailures: 0 })
    // An explicit flush records the failure and settles the best-effort events.
    await observation.flush()
    expect(exportBatch).toHaveBeenCalledTimes(2)
    expect(observation.health()).toMatchObject({ state: 'degraded', exporterFailures: 1 })
  })

  it('delivers events a background attempt failed once a best-effort sink recovers', async () => {
    let down = true
    const memory = new MemoryObservationExporter()
    const exporter: ObservationExporter = {
      id: 'flaky', supportedBoundaries: ['none'],
      export: async (batch, signal) => {
        if (down) throw new Error('PRIVATE_EXPORT/BODY~SENTINEL%')
        return await memory.export(batch, signal)
      },
    }
    const observation = createObservability({ maxBatchEvents: 1,
      exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }] })
    observation.capture(event(1))
    await new Promise(resolve => setTimeout(resolve, 20))
    down = false
    await new Promise(resolve => setTimeout(resolve, 300))
    observation.capture(event(2))
    await vi.waitFor(() => expect(observation.health().queuedEvents).toBe(0))
    expect(memory.events().map(value => value.sequence)).toEqual([1, 2])
    expect(observation.health()).toMatchObject({ state: 'healthy', exported: 2, exporterFailures: 0 })
  })

  it('paces a down exporter on its own, sheds its events only under queue pressure, and drains them once it is back',
    async () => {
    const memory = new MemoryObservationExporter()
    const recovered: number[] = []
    let up = false
    const down = vi.fn(async (batch: ObservationBatch) => {
      if (!up) throw new Error('PRIVATE_EXPORT/BODY~SENTINEL%')
      recovered.push(...batch.events.map(value => value.sequence))
      return { batchId: batch.batchId, accepted: true, retryable: false }
    })
    // Pressure starts at half of 40 queued events.
    const observation = createObservability({ maxBatchEvents: 1, maxQueueEvents: 40, exporters: [
      { exporter: memory, requirement: 'best-effort', boundary: 'none' },
      { exporter: { id: 'down', supportedBoundaries: ['none'], export: down }, requirement: 'best-effort', boundary: 'none' },
    ] })
    const sequences = () => memory.events().map(value => value.sequence)
    for (let sequence = 1; sequence <= 6; sequence++) observation.capture(event(sequence))
    // The healthy exporter does not wait out the down one's pause (250 ms).
    await vi.waitFor(() => expect(sequences()).toEqual([1, 2, 3, 4, 5, 6]), { timeout: 200 })
    expect(down).toHaveBeenCalledTimes(1)
    // A first failure is tentative: its events stay queued for it and nothing is reported.
    expect(observation.health()).toMatchObject({ state: 'healthy', exporterFailures: 0, queuedEvents: 6 })
    await new Promise(resolve => setTimeout(resolve, 300))
    observation.capture(event(7))
    await vi.waitFor(() => expect(down).toHaveBeenCalledTimes(2))
    expect(observation.health()).toMatchObject({ state: 'healthy', exporterFailures: 0 })
    // The third consecutive failure counts: it is recorded, and the exporter is down.
    await new Promise(resolve => setTimeout(resolve, 550))
    observation.capture(event(8))
    await vi.waitFor(() => expect(down).toHaveBeenCalledTimes(3))
    expect(observation.health()).toMatchObject({ state: 'degraded', exporterFailures: 1 })
    // While it is paused and down it is not called; below the pressure its events stay queued for it.
    for (let sequence = 9; sequence <= 12; sequence++) observation.capture(event(sequence))
    // (The recorded failure also emits a protected failure event, which the healthy exporter receives too.)
    await vi.waitFor(() => expect(sequences()).toEqual(expect.arrayContaining([7, 8, 9, 10, 11, 12])))
    await new Promise(resolve => setTimeout(resolve, 20))
    expect(observation.health().queuedEvents).toBeGreaterThanOrEqual(12)
    // Above it, its share is settled as failed instead of filling the queue, still without calling it.
    for (let sequence = 13; sequence <= 30; sequence++) observation.capture(event(sequence))
    await vi.waitFor(() => expect(sequences()).toEqual(expect.arrayContaining([30])))
    await vi.waitFor(() => expect(observation.health().queuedEvents).toBeLessThan(20))
    expect(down).toHaveBeenCalledTimes(3)
    // Once its pause (1 s after the third failure) ends, the probe succeeds and the kept events drain.
    up = true
    await new Promise(resolve => setTimeout(resolve, 1_050))
    observation.capture(event(31))
    await vi.waitFor(() => expect(observation.health().queuedEvents).toBe(0))
    expect(recovered).toEqual(expect.arrayContaining([30, 31]))
    await observation.shutdown()
  }, 8_000)

  it('does not call or charge an exporter whose turn comes after a hanging one used up the step deadline',
    async () => {
    const hang: ObservationExporter = {
      id: 'hang', supportedBoundaries: ['none'],
      export: async (_batch, signal) => await new Promise((_resolve, reject) => {
        signal.addEventListener('abort', () => { reject(signal.reason) }, { once: true })
      }),
    }
    const memory = new MemoryObservationExporter()
    const good = vi.fn(memory.export.bind(memory))
    const observation = createObservability({ maxBatchEvents: 1, maxQueueEvents: 10, flushTimeoutMs: 30,
      shutdownTimeoutMs: 50, exporters: [
      { exporter: hang, requirement: 'best-effort', boundary: 'none' },
      { exporter: { id: 'healthy-after-hang', supportedBoundaries: ['none'], export: good }, requirement: 'best-effort', boundary: 'none' },
    ] })
    for (let sequence = 1; sequence <= 4; sequence++) {
      observation.capture(event(sequence))
      await new Promise(resolve => setTimeout(resolve, sequence === 1 ? 100 : sequence === 2 ? 300 : 600))
    }
    // Every event reaches the healthy exporter exactly once, and no failure is charged to it.
    // (The hanging exporter's recorded failure also emits a bus event, under its own sequence.)
    const delivered = memory.events().filter(value => value.name === 'sdk.model.call').map(value => value.sequence)
    expect(delivered).toEqual([1, 2, 3, 4])
    for (const call of good.mock.results) await expect(call.value).resolves.toMatchObject({ accepted: true })
    // At most the hanging exporter's own third failure is recorded; the healthy one is never charged.
    expect(observation.health().exporterFailures).toBeLessThanOrEqual(1)
    await observation.shutdown()
  }, 5_000)

  it('sheds events that share one id under pressure without spinning the drain', async () => {
    let up = false
    const down = vi.fn(async (batch: ObservationBatch) => {
      if (!up) throw new Error('down')
      return { batchId: batch.batchId, accepted: true, retryable: false }
    })
    const observation = createObservability({ maxBatchEvents: 1, maxQueueEvents: 40, exporters: [
      { exporter: { id: 'down', supportedBoundaries: ['none'], export: down }, requirement: 'best-effort', boundary: 'none' },
    ] })
    // Three failures, each after the previous pause, take it down.
    observation.capture(event(1))
    await new Promise(resolve => setTimeout(resolve, 300))
    observation.capture(event(2))
    await new Promise(resolve => setTimeout(resolve, 550))
    observation.capture(event(3))
    await vi.waitFor(() => expect(down).toHaveBeenCalledTimes(3))
    const shared = event(10)
    let ticks = 0
    const timer = setInterval(() => { ticks++ }, 5)
    for (let index = 0; index < 25; index++) observation.capture({ ...shared, sequence: 10 + index })
    await new Promise(resolve => setTimeout(resolve, 200))
    clearInterval(timer)
    // The event loop keeps turning, and the down exporter's share is shed below the pressure line.
    expect(ticks).toBeGreaterThan(10)
    expect(observation.health().queuedEvents).toBeLessThan(20)
    expect(down).toHaveBeenCalledTimes(3)
    up = true
    await observation.shutdown()
  }, 5_000)

  it('retries a paused exporter by itself once its pause ends, without another capture', async () => {
    let down = true
    const delivered: number[] = []
    const exporter: ObservationExporter = {
      id: 'wakes', supportedBoundaries: ['none'],
      export: async (batch) => {
        if (down) throw new Error('down')
        delivered.push(...batch.events.map(value => value.sequence))
        return { batchId: batch.batchId, accepted: true, retryable: false }
      },
    }
    const observation = createObservability({ maxBatchEvents: 1,
      exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }] })
    observation.capture(event(1))
    await new Promise(resolve => setTimeout(resolve, 20))
    down = false
    await vi.waitFor(() => expect(observation.health().queuedEvents).toBe(0), { timeout: 1_000 })
    expect(delivered).toEqual([1])
    await observation.shutdown()
  })

  it('does not report a background step deadline as a flush timeout', async () => {
    const exporter: ObservationExporter = {
      id: 'slow', supportedBoundaries: ['none'],
      export: async (_batch, signal) => await new Promise((_resolve, reject) => {
        signal.addEventListener('abort', () => { reject(signal.reason) }, { once: true })
      }),
    }
    const observation = createObservability({ maxBatchEvents: 1, flushTimeoutMs: 20,
      exporters: [{ exporter, requirement: 'best-effort', boundary: 'none' }] })
    observation.capture(event(1))
    await new Promise(resolve => setTimeout(resolve, 80))
    expect(observation.health()).toMatchObject({ state: 'healthy', flushTimeouts: 0, exporterFailures: 0 })
    expect(observation.health().lastFailure).toBeUndefined()
    await observation.flush()
    expect(observation.health()).toMatchObject({ state: 'failed', flushTimeouts: 1 })
  })

  it('splits batches by event count and safely clears a bus with no exporters', async () => {
    const memory = new MemoryObservationExporter()
    const observation = createObservability({
      maxBatchEvents: 2,
      exporters: [{ exporter: memory, requirement: 'best-effort', boundary: 'none' }],
    })
    for (let sequence = 1; sequence <= 5; sequence++) observation.capture(event(sequence))
    await observation.flush()
    expect(memory.batches().map(batch => batch.events.length)).toEqual([2, 2, 1])

    const sinkless = createObservability()
    sinkless.capture(event(1))
    await expect(sinkless.flush()).resolves.toMatchObject({ complete: true, pendingEvents: 0 })
    expect(sinkless.health().queuedEvents).toBe(0)
  })
})
