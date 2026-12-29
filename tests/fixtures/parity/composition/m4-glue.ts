import { RuntimeModelCatalog } from '../../../../packages/core/src/composition/model-catalog/manager.ts'
import { captureNativeTools, captureToolChoice } from '../../../../packages/core/src/composition/agent/native-tools.ts'
import { createRuntimeLogger } from '../../../../packages/core/src/composition/logging/logger.ts'
import { runtimeHandle } from '../../../../packages/core/src/composition/agent/session-events.ts'
import { runtimeResult } from '../../../../packages/core/src/composition/agent/session-results.ts'
import { createRuntimeAgent,
  runtimeOwnsAgent } from '../../../../packages/core/src/composition/agent/session-binding.ts'
import { createConfiguredSession } from '../../../../packages/core/src/composition/agent/session-config.ts'
import {
  attachRuntimeSession, runtimeSessionConfiguration,
} from '../../../../packages/core/src/internal/rust-host/agent-session-runtime-binding.ts'
import { handleDefaults } from '../../../../packages/core/src/composition/embedding/options-transport.ts'
import { captureEmbeddingItems } from '../../../../packages/core/src/composition/embedding/input-host.ts'
import { defineModelProviderPlugin } from '../../../../packages/core/src/composition/provider/definition.ts'
import { failoverProviderPlugin } from '../../../../packages/core/src/composition/provider/failover.ts'
import { ModelAdapter } from '../../../../packages/core/src/contract/adapter.ts'
import { CLOSED_RUNTIME_LOGGER } from '../../../../packages/core/src/logging/types.ts'
import { createRuntimePlatform } from '../../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../../packages/core/src/platform/resources.ts'

async function replayCatalog() {
  let now = 1000
  let calls = 0
  const platform = { ...createRuntimePlatform(), wallNow: () => now, monotonicNow: () => now,
    randomHex: (length: number) => 'ab'.repeat(length) }
  const resources = new RuntimeResources(platform)
  const route = { id: 'a', route: 'a', name: 'A', pluginId: 'plugin', family: 'example' }
  const registry = { async modelCatalog() {
    if (++calls !== 1) throw new Error('discovery failed')
    return { state: 'fresh', models: [{ provider: 'a', id: 'm', name: 'M' }] }
  } }
  const operations = { async execute(_kind: string, options: { signal: AbortSignal },
    work: (lease: unknown) => unknown) {
    return work({ signal: options.signal, publish(fn: () => void) { fn(); return true } })
  } }
  const catalog = new RuntimeModelCatalog({ registry, operations, resources } as never, [route],
    { freshTtlMs: 10, staleTtlMs: 20, failureRetryMs: 3, maxFailureRetryMs: 10 })
  const fresh = await catalog.get('a')
  const reused = (await catalog.get('a')) === fresh
  now = 1015
  const stale = await catalog.get('a', { refresh: 'force' })
  const backedOff = (await catalog.get('a')) === stale
  now = 1031
  const unavailable = await catalog.get('a', { refresh: 'force' })
  catalog.dispose()
  resources.close()

  const events: unknown[] = []
  const logger = createRuntimeLogger({ platform, resource: { serviceName: 'example' }, content: 'metadata',
    minimumLevel: 'info', redactors: [], includeErrorStacks: false, isClosed: () => false,
    capture(event: unknown) { events.push(event); return { status: 'accepted' } }, integration() {} } as never,
  { scope: 'example', fields: { component: 'test' } })
  logger.debug('ignored')
  logger.info('hello')
  now++
  logger.child({ branch: 2 }).error('failed')

  return { catalog: { fresh, reused, stale, backedOff, unavailable, calls }, events }
}

function captureTools() {
  const nativeInput = [
    { type: 'native', name: 'web-search', allowedDomains: ['example.com'], userLocation: { city: 'Hanoi' },
      searchContentTypes: ['text', 'image'] },
    { type: 'native', name: 'image-generation', quality: 'high', partialImages: 2 },
  ]
  let invalid: unknown
  try { captureNativeTools([{ type: 'native', name: 'web-search', maxUses: -1 }]) }
  catch (error) { const e = error as Error & { code?: string }; invalid = { message: e.message, code: e.code } }
  return { nativeInput, invalid }
}

async function replayEvents() {
  let aborts = 0
  const source = {
    runId: 'run', traceId: 'trace', abort() { aborts++ },
    async *[Symbol.asyncIterator]() {
      yield { type: 'span-start', trace: { spanId: 'span' } }
      yield { type: 'text-delta', phase: 'commentary', index: 3, text: 'step', trace: { spanId: 'span' } }
      yield { type: 'tool-result', call: { callId: 'call', toolName: 'example' },
        result: { isError: true, error: { code: 'TOOL_DENIED' } } }
    },
  }
  const report = Promise.resolve({ status: 'success', usage: {} })
  const run = runtimeHandle(source as never, report as never, Promise.resolve(undefined) as never,
    { nativeProvider: 'a', includeTraceEvents: false })
  const projected: unknown[] = []
  for await (const event of run) projected.push(event)
  const repeated = await run[Symbol.asyncIterator]().next().catch((error: Error) => error.message)
  const early = runtimeHandle(source as never, report as never, Promise.resolve(undefined) as never,
    { nativeProvider: 'a', includeTraceEvents: false })
  const iterator = early[Symbol.asyncIterator]()
  await iterator.next()
  await iterator.return?.()
  const finalReport = { runId: 'run', traceId: 'trace', status: 'success', usage: { examples: 1 } }
  const result = await runtimeResult(Promise.resolve({ text: 'done', outcome: {
    completed: true, reason: { kind: 'stop' },
  } }) as never, Promise.resolve(finalReport) as never, () => ({ answer: 1 }))

  return { sessionEvents: { projected, repeated, aborts }, result }
}

function replayFailover() {
  const order: string[] = []
  class Adapter extends ModelAdapter { async *stream(): AsyncIterable<never> {} }
  const member = (id: string) => defineModelProviderPlugin({ id, displayName: id, routes: [id], setup(registrar) {
    order.push(`setup:${id}`)
    registrar.registerAdapter(new Adapter())
    return () => { order.push(`close:${id}`); return undefined }
  } })
  const failover = failoverProviderPlugin({ id: 'failover', defaultModel: 'gpt-6-luna',
    members: [{ plugin: member('one') }, { plugin: member('two') }] })
  const cleanup = failover.setup({ logger: CLOSED_RUNTIME_LOGGER,
    registerAdapter(routes: readonly string[]) {
      order.push(...routes)
      return Object.assign(() => {}, { replace() {} })
    },
    use() { return () => {} },
  } as never)
  cleanup?.()
  return { order, routes: failover.routes, defaultModel: failover.defaultModel }
}

export async function replayCompositionGlue(): Promise<Record<string, unknown>> {
  const { catalog, events } = await replayCatalog()
  const { nativeInput, invalid } = captureTools()
  const { sessionEvents, result } = await replayEvents()
  const failover = replayFailover()
  const sessionOrder: string[] = []
  const session = { lifecycle: { registry: {}, trackIn() { sessionOrder.push('track') } } }
  attachRuntimeSession(session as never, undefined as never, undefined as never, {
    compact: undefined as never, onConfigure() { sessionOrder.push('configure') },
  })
  let overrides: unknown, forwarded: unknown
  const legacy = { id: 'fixture', tools: [], skills: [], nativeTools: [], with(value: unknown) {
    overrides = value
    return { createSession(value: unknown) { forwarded = value; return session } }
  } }
  const sessionHost = { operations: { assertActive() { sessionOrder.push('assert') } } }
  const definition = { legacy, model: { provider: 'a', id: 'gpt-6-luna' }, maxTokens: 5, toolSources: [] }
  const configured = createConfiguredSession(sessionHost as never, definition as never, {}, { oneShot: true,
    preparedTeamOptions: { conversationId: 'conversation', runtimeLimits: { maxSteps: 3, observerTimeoutMs: 25 } },
  })
  const configuration = runtimeSessionConfiguration(session as never)
  const agent = createRuntimeAgent(sessionHost as never, definition as never)
  const embeddingValues = ['plain', [{ type: 'text', text: 'Xin chào' }]]
  return { catalog, events, sessionEvents, result,
    sessionConfig: { order: sessionOrder, overrides, forwarded: JSON.parse(JSON.stringify(forwarded)) as unknown,
      observerTimeoutMs: configured.observerTimeoutMs,
      provider: configuration?.provider, model: configuration?.model, maxTokens: configuration?.maxTokens,
      oneShot: configuration?.oneShot, owned: runtimeOwnsAgent(sessionHost as never, agent),
      foreign: runtimeOwnsAgent({} as never, agent) },
    failover,
    embeddingInput: { items: captureEmbeddingItems(embeddingValues), identity: handleDefaults({
      provider: 'fixture', model: 'first',
      fallback: [{ model: 'other', compatibilityIdentity: 'same-space' }],
    }).identity },
    native: { input: nativeInput, tools: captureNativeTools(nativeInput),
      choice: captureToolChoice({ type: 'native', name: 'web-search' }), invalid } }
}
