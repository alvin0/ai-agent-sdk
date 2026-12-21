import { selectBatch } from '../../../packages/core/src/composition/queue/select-batch.ts'
import type { DeliveryQueueEntry } from '../../../packages/core/src/composition/queue/types.ts'
import { preflightRuntimeProviders } from '../../../packages/core/src/composition/embedding/preflight.ts'
import { providerTopology, resolveAgentModel } from '../../../packages/core/src/composition/provider/model-selection.ts'
import { prepareDeliveryEvent, preparedEventBytes } from '../../../packages/core/src/composition/delivery/event.ts'
import { RuntimeEmbedding } from '../../../packages/core/src/composition/embedding/manager.ts'
import { EmbeddingRegistry } from '../../../packages/core/src/composition/embedding/registry.ts'
import { RuntimeOperations } from '../../../packages/core/src/composition/lifecycle/operations.ts'
import { FakeEmbeddingAdapter } from '../../fixtures/embedding/fake-adapter.ts'
import { event } from './delivery-fixtures.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { DeliveryStaging } from '../../../packages/core/src/composition/delivery/staging.ts'
import { DeliveryQueueStore } from '../../../packages/core/src/composition/queue/store.ts'
import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { preflightExporterIdentities, captureExporterMethods } from '../../../packages/core/src/composition/exporter/preflight.ts'
import { RuntimeExporters } from '../../../packages/core/src/composition/exporter/lifecycle.ts'
import { assessIntegrationCompleteness } from '../../../packages/core/src/composition/logging/completeness.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { registration } from './exporter-fixtures.ts'

const fixture = new URL('../../fixtures/parity/composition/exporters.json', import.meta.url)

async function recordExporters() {
  const calls: string[] = []
  const source = (id: string, fails = false) => ({
    kind: 'observation-exporter' as const, apiVersion: 1 as const, id, supportedBoundaries: ['none' as const],
    async ready() { calls.push(`ready:${this.id}`) },
    async shutdown() { calls.push(`shutdown:${this.id}`); if (fails) throw new Error('private detail') },
    async export() { throw new Error('unexpected export') },
  })
  const input = [registration(source('first')), registration(source('borrowed'), 'borrowed'),
    registration(source('last', true))]
  const plan = preflightExporterIdentities(input)
  const resources = new RuntimeResources(createRuntimePlatform())
  const exporters = new RuntimeExporters(captureExporterMethods(plan), resources)
  try {
    await exporters.ready(resources.platform.monotonicNow() + 1000)
    const closed = await exporters.close(resources.platform.monotonicNow() + 1000)
    const failures = [
      [input[0], input[0]],
      [{ ...input[0], boundary: 'local-durable' }],
      [{ ...input[0], ownership: 'unknown' }],
    ].map(rows => {
      try { preflightExporterIdentities(rows); throw new Error('unexpected success') }
      catch (error) { return { ...error as object } }
    })
    return { identities: plan.registrations, calls, closed, failures }
  } finally { resources.close() }
}

it('replays the TypeScript recording for exporter identity, readiness and shutdown', async () => {
  const actual = await recordExporters()
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

const loggingFixture = new URL('../../fixtures/parity/composition/integration.json', import.meta.url)

it('replays the TypeScript recording for integration evidence reconciliation', () => {
  const inputs = JSON.parse(readFileSync(loggingFixture, 'utf8')) as {
    input: Parameters<typeof assessIntegrationCompleteness>[0]
    result: ReturnType<typeof assessIntegrationCompleteness>
  }[]
  for (const { input, result } of inputs) expect(assessIntegrationCompleteness(input)).toEqual(result)
})

const queueFixture = new URL('../../fixtures/parity/composition/queue.json', import.meta.url)

it('replays the TypeScript recording for queue admission and protected eviction', () => {
  const resource = createRuntimeResource(undefined, createRuntimePlatform())
  const staging = new DeliveryStaging([], () => undefined)
  const evicted: number[] = []
  const options = { maxEvents: 2 }
  const queue = new DeliveryQueueStore(resource, staging, options, { onEvict: entry => evicted.push(entry.ordinal) })
  const template = event()
  const inputs = (['verbose', 'normal', 'critical', 'critical'] as const).map((priority, index) => ({
    ...template, eventId: String(index + 1).padStart(32, '0'), sequence: index + 1, priority,
    occurredAt: '2026-01-01T00:00:00.000Z',
  }))
  const accepted = inputs.map((input, index) => {
    const admission = queue.admitEvent(input)
    if (index === 0 && admission.entry) queue.protect([admission.entry])
    const { item: _item, ...metadata } = admission.entry ?? {}
    return Object.keys(metadata).length ? { ...admission, entry: metadata } : admission
  })
  const entryInputs = inputs.map(input => ({
    kind: 'event', id: input.eventId, runId: input.correlation.runId, sequence: input.sequence,
    priority: input.priority, bytes: preparedEventBytes(prepareDeliveryEvent(input, resource)),
  }))
  const retained = queue.activeEntries().map(entry => entry.ordinal)
  const actual = { options, envelope: queue.batchEnvelopeBytes, inputs: entryInputs, accepted, retained, evicted, stats: queue.stats() }
  expect(actual).toEqual(JSON.parse(readFileSync(queueFixture, 'utf8')))
})

const managerFixture = new URL('../../fixtures/parity/composition/embedding-manager.json', import.meta.url)

it('replays the TypeScript recording for embedding handle reuse and eviction', () => {
  const registry = new EmbeddingRegistry()
  registry.registerEmbeddingAdapter(['fixture'], new FakeEmbeddingAdapter())
  const resources = new RuntimeResources(createRuntimePlatform())
  const manager = new RuntimeEmbedding({
    registry, operations: new RuntimeOperations(resources), options: { maxCachedHandles: 2 },
  })
  try {
    const inputs = [4, 4, 8, 4, 16, 8].map(dimensions => ({
      provider: 'fixture', model: 'text-embedding-3-small', dimensions,
    }))
    const known: unknown[] = []
    const references = inputs.map(input => {
      const handle = manager.model(input)
      const previous = known.indexOf(handle)
      return previous < 0 ? known.push(handle) - 1 : previous
    })
    const actual = { inputs, references, cached: manager.cachedHandleCount }
    expect(actual).toEqual(JSON.parse(readFileSync(managerFixture, 'utf8')))
  } finally { manager.dispose(); resources.close() }
})

const providerFixture = new URL('../../fixtures/parity/composition/providers.json', import.meta.url)

it('replays the TypeScript recording for provider preflight and model selection', () => {
  const generation = {
    kind: 'model-provider-plugin', apiVersion: 1, id: 'generation', displayName: 'Generation',
    routes: ['shared', 'alias'], defaultModel: { provider: 'shared', id: 'default' },
  }
  const embedding = { ...generation, kind: 'embedding-provider-plugin', id: 'embedding', displayName: 'Embedding' }
  const inputs = [
    { providers: [generation, embedding], defaultProvider: 'shared' },
    { providers: [generation, { ...embedding, kind: 'unknown' }, { ...generation, id: 'other' }, generation] },
    { providers: [generation], defaultProvider: 'alias' },
  ]
  const attempts = [undefined, { provider: 'shared', id: 'explicit' }, { provider: 'alias' }, { provider: 'missing' }]
  const actual = inputs.map(input => {
    try {
      const plan = preflightRuntimeProviders(input.providers, input.defaultProvider)
      return { input, plan, topology: providerTopology(plan.generation), models: attempts.map(target => {
        try { return { target, value: resolveAgentModel(plan.generation, target) } }
        catch (error) { return { target, error: { ...error as object, message: (error as Error).message } } }
      }) }
    } catch (error) { return { input, error: { ...error as object } } }
  })
  expect(JSON.parse(JSON.stringify(actual))).toEqual(JSON.parse(readFileSync(providerFixture, 'utf8')))
})

it('replays the TypeScript recording for batch prefixes', () => {
  const fixture = new URL('../../fixtures/parity/composition/batch-prefix.json', import.meta.url)
  const recording = JSON.parse(readFileSync(fixture, 'utf8')) as {
    input: { sizes: number[]; start: number; empty: number; bytes: number; count: number }
    selected?: number[]
    error?: string
  }[]
  for (const { input, selected, error } of recording) {
    const entries = input.sizes.map((size, index) => ({
      ordinal: index + 1, bytes: Math.abs(size), kind: size < 0 ? 'run-record' : 'event',
    })) as DeliveryQueueEntry[]
    const select = () => selectBatch(entries, input.start, input.empty, {
      maxBatchEvents: input.count, maxBatchBytes: input.bytes,
    }).map(entry => entry.ordinal)
    if (error === undefined) expect(select()).toEqual(selected)
    else expect(select).toThrow(error)
  }
})
