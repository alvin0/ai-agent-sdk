import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { cloneRuntimeAgentDefinition, defineRuntimeAgentDefinition } from '../../../packages/core/src/composition/agent/definition.ts'
import type { RuntimeAgentDefinition, RuntimeAgentDefinitionInput } from '../../../packages/core/src/composition/agent/types.ts'
import { requireCompositionRuntime } from '../../../packages/core/src/internal/rust-host/composition.ts'
import { captureInterceptors, captureRuntimeContextSections, captureUsagePolicy } from '../../../packages/core/src/composition/agent/policy.ts'
import { createRunTerminalRecord } from '../../../packages/core/src/composition/delivery/terminal.ts'
import { finalizeRuntimeRunReport } from '../../../packages/core/src/composition/observation/final-report.ts'
import { ledgerReport } from './delivery-fixtures.ts'
import { AgentRuntimeConstructionError } from '../../../packages/core/src/composition/common/errors.ts'
import type { ModelProviderRegistrar } from '../../../packages/core/src/plugin/provider-plugin.ts'
import type { EmbeddingProviderRegistrar } from '../../../packages/core/src/composition/embedding/plugin-types.ts'
import { captureInvocationOptions, captureRuntimeSessionOptions } from '../../../packages/core/src/composition/agent/options.ts'
import { captureRuntimeOwnerOptions } from '../../../packages/core/src/composition/runtime/config.ts'
import { createRuntimeCompositionOwner } from '../../../packages/core/src/composition/runtime/owner.ts'
import { ModelAdapter } from '../../../packages/core/src/contract/adapter.ts'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { createDeliveryBatch } from '../../../packages/core/src/composition/delivery/batch.ts'
import { captureProcessors } from '../../../packages/core/src/composition/observation/extensions.ts'
import { resolveCatalogPolicy, captureCatalogOptions } from '../../../packages/core/src/composition/model-catalog/options.ts'
import { createObservability } from '../../../packages/core/src/observability/bus.ts'
import { AgentMemory } from '../../../packages/core/src/agent/memory/memory.ts'
import { captureMemoryBinding, defineMemoryStore } from '../../../packages/core/src/composition/memory/definition.ts'
import { createRuntimeMemoryPersistence } from '../../../packages/core/src/composition/memory/run.ts'
import { RuntimeOperations } from '../../../packages/core/src/composition/lifecycle/operations.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { EmbeddingRegistry } from '../../../packages/core/src/composition/embedding/registry.ts'
import { FakeEmbeddingAdapter } from '../../fixtures/embedding/fake-adapter.ts'
import { CLOSED_RUNTIME_LOGGER } from '../../../packages/core/src/logging/types.ts'
import { captureToolSources, defineToolSource } from '../../../packages/core/src/composition/tool-source/definition.ts'
import { snapshotToolSources } from '../../../packages/core/src/composition/tool-source/snapshot.ts'

function expectRecording(name: string, actual: unknown): void {
  const fixture = new URL(`../../fixtures/parity/composition/${name}.json`, import.meta.url)
  expect(JSON.parse(JSON.stringify(actual))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
}

it('matches the TypeScript recording for continuation', async () => {

  const sample = (operation: string, inputs: unknown[], capture: (input: never) => unknown) => inputs.map(input => {
    try { return { operation, input, result: capture(input as never) } }
    catch (error) { return { operation, input, error: { name: (error as Error).name, message: (error as Error).message } } }
  })
  const captures = [
    ...sample('captureInvocation', [{ maxTokens: 2, imagePolicy: 'project' }, { maxTokens: 0 },
      { includeTraceEvents: 1 }, { model: { provider: 'x', id: 'y' } }, { documentPolicy: null }, { missing: true }],
    captureInvocationOptions),
    ...sample('captureSession', [{}, { strictSkillCandidates: true, conversationId: 'fixture', memory: false },
      { strictSkillCandidates: null }, { unknown: 'invalid' }], captureRuntimeSessionOptions),
    ...sample('captureOwner', [{ providers: [] }, { providers: [], observability: { mode: 'audit', maxQueueEvents: 12 } },
      { providers: [], observability: { includeErrorStacks: 5 } }, { providers: [], closeTimeoutMs: 0 }],
    captureRuntimeOwnerOptions),
  ]
  const calls: string[] = []
  class Adapter extends ModelAdapter {
    async *stream() { yield { type: 'finish' as const, reason: { kind: 'stop' as const } } }
  }
  const providers = ['one', 'two'].map(id => ({
    kind: 'model-provider-plugin' as const, apiVersion: 1 as const, id, displayName: id, routes: [id],
    setup(registrar: { registerAdapter(routes: string[], adapter: Adapter): unknown }) {
      calls.push('setup:' + id)
      registrar.registerAdapter([id], new Adapter())
      return () => { calls.push('close:' + id) }
    },
  }))
  const runtime = await createRuntimeCompositionOwner({ providers })
  const close = await runtime.close()
  expectRecording('continuation', { captures, lifecycle: { calls, components: close.components, quiescenceEnd: close.quiescenceEnd } })
})

it('matches the TypeScript recording for delivery-options', () => {
  const platform = createRuntimePlatform()
  const resource = createRuntimeResource(undefined, platform)
  const record = (inputs: unknown[], handler: (value: never) => unknown) => inputs.map(input => {
    try { return handler(input as never) } catch (error) { return { name: (error as Error).name, message: (error as Error).message } }
  })
  const methods = (id: string) => ({ id, transform: (value: unknown) => value })
  expectRecording('delivery-options', {
    batch: record([{}, { maxItems: 0 }, { maxBytes: 1 }], options => createDeliveryBatch(resource, { events: [], records: [] }, platform, options)),
    processors: record([[methods('safe')], [methods('duplicate'), methods('duplicate')], [methods(' bad')]], captureProcessors),
    refresh: record([undefined, { refresh: 'force' }, { refresh: 'invalid' }], captureCatalogOptions),
    catalog: record([{}, { freshTtlMs: 0, staleTtlMs: 5 }, { failureRetryMs: 10, maxFailureRetryMs: 9 }], resolveCatalogPolicy),
  })
})

it('matches the TypeScript recording for memory-store', async () => {

  const logger = createObservability().logger()
  const snapshot = new AgentMemory().snapshot()
  const calls: string[] = []
  const store = defineMemoryStore({
    id: 'fixture',
    async load(key) { calls.push('load:' + key); return undefined },
    async commit(input) { calls.push('commit:' + input.key); throw new Error('failure') },
  })
  const binding = captureMemoryBinding({ store, bindingId: 'fixture', scope: { kind: 'fixed', key: 'fixture-key', sharedAcrossSessions: true }, requirement: 'best-effort' })
  const operations = createRuntimeMemoryPersistence(binding, 'fixture-agent')
  const signal = new AbortController().signal
  const load = await operations.load('conversation', signal, logger)
  const commit = await operations.commit('conversation', { snapshot, expectedRevision: null }, signal, logger)
  expectRecording('memory-store', { calls, load, commit })
})

it('matches the TypeScript recording for quiescence', async () => {
  const operations = new RuntimeOperations(new RuntimeResources(createRuntimePlatform()))
  const leases = [operations.acquire('embedding-call'), operations.acquire('agent-run')]
  for (const lease of leases) lease.signal.addEventListener('abort', () => lease.settle(), {once: true})
  const report = await operations.beginClose({timeoutMs: 1000})
  operations.finishClose()
  expectRecording('quiescence', report)
})

it('matches the TypeScript recording for embedding-topology', () => {
  const registry = new EmbeddingRegistry()
  const wide = registry.registerEmbeddingAdapter(['shared'], new FakeEmbeddingAdapter())
  const scopedAdapter = new FakeEmbeddingAdapter()
  const scoped = registry.registerEmbeddingAdapter(['shared'], scopedAdapter, ['scoped'])
  const before = registry.listRoutes()
  const wins = registry.resolve('shared', 'scoped').adapter === scopedAdapter
  scoped.replace(['alternate'])
  const after = registry.listRoutes()
  wide()
  let failure: string | undefined
  try { wide.replace(['new']) } catch (error) { failure = (error as {code: string}).code }
  expectRecording('embedding-topology', { before, wins, after, failure, final: registry.listRoutes() })
})

it('matches the TypeScript recording for tool-source', () => {
  const source = defineToolSource({ id: 'source', snapshot: () => ({ revision: 'r1', tools: [] }) })
  const errors: unknown[] = []
  for (const sources of [[source, source], [{ ...source, apiVersion: 2 }]]) {
    try { captureToolSources(sources) } catch (error) { errors.push({ ...(error as object) }) }
  }
  const snapshot = snapshotToolSources(captureToolSources([source]), new AbortController().signal, CLOSED_RUNTIME_LOGGER)
  expectRecording('tool-source', { errors, snapshot })
})

it('matches the TypeScript recording for authoring and cloning agent definitions', () => {
  const baseline = { id: 'agent', model: { provider: 'fixture', id: 'fixture-model' }, instructions: 'Reply' }
  const cases = [{}, { effort: 2 }, { maxTokens: 400, commentary: 'while-working', compaction: false }, { unknown: true }]
  const definitions = cases.map(change => {
    try { return defineRuntimeAgentDefinition({ ...baseline, ...change } as RuntimeAgentDefinitionInput) }
    catch (error) { return { name: (error as Error).name, message: (error as Error).message } }
  })
  const clone = cloneRuntimeAgentDefinition(definitions[0] as RuntimeAgentDefinition, {
    id: 'clone', instructions: 'Updated',
  })
  expectRecording('agent-definition', { definitions, clone })
})

it('matches the TypeScript recording for team options, member order and events', async () => {
  class Adapter extends ModelAdapter {
    async *stream() { yield { type: 'finish' as const, reason: { kind: 'stop' as const } } }
  }
  const runtime = await createRuntimeCompositionOwner({
    providers: [{
      kind: 'model-provider-plugin', apiVersion: 1, id: 'fixture', displayName: 'Fixture',
      routes: ['fixture'], defaultModel: { provider: 'fixture', id: 'model' },
      setup(registrar) { registrar.registerAdapter(['fixture'], new Adapter()) },
    }],
  })
  try {
    const agent = runtime.agent({ id: 'fixture-agent', instructions: 'Reply' })
    const members = [{ name: 'Alpha', agent }, { name: 'Beta', agent }]
    const events: string[] = []
    const team = runtime.team({ id: 'fixture-team', members, onEvent: event => { events.push(event.type) } })
    const fixture = new URL('../../fixtures/parity/composition/team-options.json', import.meta.url)
    const expected = JSON.parse(readFileSync(fixture, 'utf8'))
    expect(() => runtime.team({ id: 'duplicate', members: [members[0]!, members[0]!] })).toThrow(
      expect.objectContaining({ code: expected.error.code, conflict: expected.error.conflict }),
    )
    await team.close()
    expect(team.memberNames).toEqual(expected.names)
    expect(events).toEqual(expected.events)
  } finally { await runtime.close() }
})

it('matches the TypeScript recording for mixed activation and rollback', async () => {
  const trace: string[] = []
  class Adapter extends ModelAdapter {
    async *stream() { yield { type: 'finish' as const, reason: { kind: 'stop' as const } } }
  }
  const generation = {
    kind: 'model-provider-plugin', apiVersion: 1, id: 'generation', displayName: 'Generation', routes: ['gen'],
    setup(registrar: ModelProviderRegistrar) {
      trace.push('setup:gen')
      registrar.registerAdapter(['gen'], new Adapter())
      return () => { trace.push('close:gen') }
    },
  } as const
  const embedding = (fail: boolean) => ({
    kind: 'embedding-provider-plugin', apiVersion: 1, id: 'embeddings', displayName: 'Embeddings', routes: ['emb'],
    setup(registrar: EmbeddingProviderRegistrar) {
      trace.push('setup:emb')
      registrar.registerEmbeddingAdapter(['emb'], new FakeEmbeddingAdapter())
      if (fail) throw 'setup-failed'
      return () => { trace.push('close:emb') }
    },
  } as const)
  const runtime = await createRuntimeCompositionOwner({ providers: [generation, embedding(false)] })
  const close = await runtime.close()
  const success = { trace: trace.splice(0), reports: close.components }
  let failed: unknown
  try { await createRuntimeCompositionOwner({ providers: [generation, embedding(true)] }) }
  catch (error) {
    if (!(error instanceof AgentRuntimeConstructionError)) throw error
    const { failureCode, stage, reason, component, cleanup } = error
    failed = { trace, failureCode, stage, reason, component, cleanup }
  }
  expectRecording('activation', { success, failed })
})

it('matches the TypeScript recording for terminal delivery', async () => {
  const fixture = new URL('../../fixtures/parity/composition/final-delivery.json', import.meta.url)
  const rows = JSON.parse(readFileSync(fixture, 'utf8')) as {
    input: {
      runId: string; prior: Parameters<typeof finalizeRuntimeRunReport>[1]
      terminal: Parameters<typeof finalizeRuntimeRunReport>[2]; policy: Parameters<typeof finalizeRuntimeRunReport>[3]
    }
    result?: Parameters<typeof finalizeRuntimeRunReport>[1]; error?: string
  }[]
  for (const { input, result, error } of rows) {
    const record = createRunTerminalRecord(await ledgerReport(input.runId))
    const finalize = () => finalizeRuntimeRunReport(record, input.prior, input.terminal, input.policy).delivery
    if (error === undefined) expect(finalize()).toEqual(result)
    else expect(finalize).toThrow(expect.objectContaining({ name: error }))
  }
})

it('matches the TypeScript recording for agent callbacks', () => {
  const record = (inputs: unknown[], capture: (input: unknown) => unknown) => inputs.map(input => {
    try { return capture(input) }
    catch (error) { return { name: (error as Error).name, message: (error as Error).message } }
  })
  const noop = () => undefined
  expectRecording('agent-policy', {
    usage: record([{}, { onMissing: 'estimate', estimateTimeoutMs: 5, estimator: { id: 'est', estimate: noop } },
      { onMissing: 'deny' }, { estimateTimeoutMs: 0 }], captureUsagePolicy),
    interceptors: record([[{ name: 'fixture', before: noop }], [{ name: ' ', before: noop }],
      [{ name: 'invalid', around: true }]], captureInterceptors),
    sections: record([[{ id: 'fixture', resolve: noop, retractionText: 'gone' }],
      [{ id: 'bad', resolve: true }]], captureRuntimeContextSections),
  })
})

it('matches the TypeScript recording for diagnostic retention', () => {
  const fixture = new URL('../../fixtures/parity/composition/diagnostic-budget.json', import.meta.url)
  const rows = JSON.parse(readFileSync(fixture, 'utf8')) as {
    maxEvents: number; maxBytes: number; sizes: number[]
    steps: { evicted: number; counters: number[] }[]
  }[]
  const { DiagnosticRingBudget } = requireCompositionRuntime()
  if (DiagnosticRingBudget === undefined) throw new Error('Missing Rust diagnostic ring')
  for (const row of rows) {
    const budget = new DiagnosticRingBudget(row.maxEvents, row.maxBytes)
    try {
      expect(row.sizes.map(size => ({ evicted: budget.record(size), counters: [...budget.counters()] }))).toEqual(row.steps)
    } finally { budget.free?.() }
  }
})
