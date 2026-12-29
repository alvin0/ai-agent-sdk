import { adapterHooks, type AdapterStreamInput, type PreparedDispatch,
  type RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import { ModelAdapter, type PreparedAdapterCall } from "../../contract/adapter.ts"
import type { GenerateOptions } from "../../contract/generate-options.ts"
import type { ModelInvocationContext } from "../../observation/report.ts"
import type { StreamChunk } from "../../stream/chunk.ts"
import type { StreamMiddleware } from "../../plugin/provider-plugin.ts"
import type { CreateModelCallHandleOptions } from "../../runtime/model-call-handle.ts"
import { createRegistryStream } from "../../runtime/registry-dispatch.ts"
import { requireModelRuntime } from "../../runtime/require-runtime.ts"
import { captureDispatch } from "./catalog-window.ts"
import { modelCallPacket } from "./run-engine-model.ts"
import type { RegistryRoutes } from "../../runtime/registry-routes.ts"
import type { ModelRegistry, ModelRegistryOptions } from "../../runtime/registry.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { captureLimit, valueTag, hostError } from "./session-bindings.ts"
import { registryDefaultProbes } from "./history-window.ts"
import { performWire } from "./host-executor.ts"
import { RouteStore } from "./registry-route-store.ts"

import { AdapterFacts as Fact, AdapterGrant as Grant } from "./run-guard-limits.ts"
import { effectReceipt } from "./run-effect-binding.ts"

interface Ports {
  store: RouteStore
  dispatch: boolean
  state: RegistryState
  middleware: StreamMiddleware[]
  marker: string
  inherits(adapter: ModelAdapter, prototype: ModelAdapter): boolean
}
const registries = new WeakMap<ModelRegistry, Ports>()

interface Hooks {
  RegistryRoutes: typeof RegistryRoutes
  SDK_VERSION: string
  validateRuntimeDefaults: typeof import("../../runtime/registry-support.ts").validateRuntimeDefaults
  deepFreeze: typeof import("../../primitives/index.ts").deepFreeze
}

export function registerRunAdapter(providers: readonly string[], adapter: ModelAdapter, state: unknown) {
  return (state as {routes: RegistryRoutes}).routes.registerAdapter(providers, adapter)
}

const memo = {}

/** Rust names the members. Each lookup reads them again, because an adapter can replace its own at any time. */
const inherits = (names: string[]) => (own: Record<string, unknown>, base: Record<string, unknown>) =>
  names.every(name => own[name] === base[name])

export function bindRunEngineRegistry(options: ModelRegistryOptions, owner: ModelRegistry, hooks: Hooks): unknown {
  const runtime = requireRustRuntime()
  const { maxCatalogModels: models, maxCatalogBytes: bytes, observation, defaults: supplied,
    observationResource: identity } = options
  probes ??= effectReceipt<readonly number[]>("adapterProbe", probeMask)
  const empty = {}
  return runtime.coreJsGlue("runEffects", ["constructRegistry", {
    empty, supplied, identity, observation, owner, registries, runtime, RouteStore, hostError, memo, inherits,
    performWire,
  }, hooks, JSON.stringify([
    captureLimit(models), captureLimit(bytes), valueTag(observation), valueTag(supplied), valueTag(identity),
    registryDefaultProbes.some(key => key in empty),
  ])])
}

export function registeredRunEngineAdapter(registry: ModelRegistry, provider: string): ModelAdapter | undefined {
  return registries.get(registry)?.store.get(provider)?.adapter
}

export function hasRunEngineAdapterLookup(registry: ModelRegistry): boolean {
  return Boolean(registries.get(registry)?.dispatch)
}

// Request the entire finite set of decisions once, before the first lookup.
// Only the disposition is reusable. The live route and methods stay in the registry.
const probeMask = Object.values(Fact).reduce<number>((mask, bit) => mask | bit, 0)
let probes: readonly number[] | undefined
function probe(facts: number) {
  return probes![facts]
}

function liveRegistration(ports: Ports, provider: string) {
  let facts = (ports.dispatch ? Fact.enabled : 0) | (ports.middleware.length ? Fact.middleware : 0)
  if (probe(facts) !== Grant.lookup) return
  const registration = ports.store.get(provider)
  if (!registration) return
  facts |= Fact.registered | (registration.pluginId !== undefined ? Fact.plugin : 0)
  return probe(facts) === Grant.inspect ? { registration, facts } : undefined
}

function eligible(facts: number, matches: boolean) {
  return probe(facts | Fact.inspected | (matches ? Fact.eligible : 0)) === Grant.useAdapter
}

export function runEngineAdapter(registry: ModelRegistry, provider: string): ModelAdapter | undefined {
  const ports = registries.get(registry)
  if (!ports) return
  const live = liveRegistration(ports, provider)
  if (!live) return
  const adapter = live.registration.adapter
  return eligible(live.facts, ports.inherits(adapter, ModelAdapter.prototype)) ? adapter : undefined
}

export function transportRegistration(registry: ModelRegistry, provider: string) {
  const ports = registries.get(registry)
  if (!ports) return
  const live = liveRegistration(ports, provider)
  if (!live) return
  const prototype: object | null = Object.getPrototypeOf(live.registration.adapter)
  const marker = Symbol.for(ports.marker)
  const descriptor = prototype && Object.getOwnPropertyDescriptor(prototype, marker)
  if (!eligible(live.facts, descriptor?.value === true)) return
  return { registration: live.registration, state: ports.state, store: ports.store }
}

export interface RegistryState extends Pick<AdapterStreamInput, "maxCatalogBytes" | "defaults"> {
  routes: RegistryRoutes
  middleware: StreamMiddleware[]
}
export type CallInput = (CreateModelCallHandleOptions & { registry?: undefined; prepared?: undefined })
  | (Omit<CreateModelCallHandleOptions, "stream" | "dispatchState"> & {
    registry: RegistryState; prepared?: PreparedDispatch | undefined
  })
type Source = AsyncIterator<StreamChunk>
export type OpenAdapter = {
  source?: Source | undefined
  signal?: AbortSignal | undefined
  failure?: StreamChunk
  first?: ReturnType<typeof adapterHooks.readAdapterItem> | undefined
}
type Dispatch = Pick<PreparedDispatch, "config" | "modelInfo" | "dispatch">
  & { merge?: boolean; projection?: Projection }
type Open = { input: CallInput; context: ModelInvocationContext; onDispatch(): void }

export function openRegistrySource({ input, context, onDispatch }: Open) {
  const { registry, options, prepared } = input
  if (!registry) return { iterator: input.stream(context)[Symbol.asyncIterator]() }
  const { routes, middleware, maxCatalogBytes, defaults } = registry
  const host = {
    registration: (provider: string) => routes.registration(provider),
    registeredAdapter: (provider: string) => routes.find(provider)?.adapter,
    maxCatalogBytes, defaults,
  }
  if (middleware.length) {
    const stream = createRegistryStream(options, context, onDispatch, { ...host, chain: [...middleware], prepared })
    return { iterator: stream[Symbol.asyncIterator]() }
  }
  return { adapter: { ...host, options, context, onDispatch, ...prepared && { prepared } } }
}

export function failureChunk(reason: unknown, signal?: AbortSignal): StreamChunk {
  const failure = adapterHooks.normalizeModelFailure(reason)
  const kind = modelCallPacket<"aborted" | "error">("failure",
    { code: failure.code, aborted: signal?.aborted === true })
  return { type: "finish", reason: { kind, failure } }
}

function resolved(input: AdapterStreamInput, registration: RuntimeAdapterRegistration,
  call: PreparedAdapterCall): Dispatch {
  const { options, defaults, maxCatalogBytes } = input
  const provider = registration.provider.id, model = options.model, info = call.model
  const plan = captureDispatch(provider, model, info, maxCatalogBytes, defaults, options)
  const modelInfo = plan?.model ?? adapterHooks.normalizeResolvedModelInfo(provider, model, info,
    { maxBytes: maxCatalogBytes, defaults })
  const config = plan?.config ?? adapterHooks.resolveCallWithModelInfo(options, modelInfo, defaults).config
  return { modelInfo, config, dispatch: (request, context) => call.stream(request, context),
    ...plan && { merge: plan.merge, projection: plan.projection } }
}

function bound(options: GenerateOptions, prepared: PreparedDispatch): Dispatch {
  if (!adapterHooks.callConfigEquals(options, prepared.config)) {
    const [message, code] = modelCallPacket<[string, string]>("conflict", {})
    throw new adapterHooks.ModelError(message, code)
  }
  return { modelInfo: prepared.modelInfo, config: prepared.config, dispatch: prepared.dispatch }
}

function toolNames(options: GenerateOptions, info: Dispatch["modelInfo"]) {
  for (const tool of options.tools ?? []) {
    if (!adapterHooks.isNativeToolSchema(tool)) continue
    const issue = modelCallPacket<[string, string] | null>("nativeTool",
      { id: info.id, provider: info.provider, supported: info.nativeTools, name: tool.name })
    if (issue) throw new adapterHooks.ModelError(...issue)
  }
}

type Projection = { input: boolean; tools: boolean; replay: boolean }
function projection(request: GenerateOptions, info: Dispatch["modelInfo"], sanitized: boolean) {
  const images = sanitized && request.imagePolicy !== undefined
  const documents = sanitized && !images && request.documentPolicy !== undefined
  const native = info.nativeTools !== undefined
  return modelCallPacket<Projection>("project", { sanitized, images, documents, native })
}

function project(input: AdapterStreamInput, adapter: ModelAdapter, plan: Dispatch) {
  const { options, prepared } = input
  const merge = plan.merge ?? !adapterHooks.callConfigEquals(options, plan.config)
  const request = merge ? { ...options, ...plan.config } : options
  const summary = prepared && adapterHooks.summaryReplayFor(options)
  const sanitized = summary !== undefined && summary === request.messages
  const checks = plan.projection ?? projection(request, plan.modelInfo, sanitized)
  const projected = checks.input ? adapterHooks.projectCallInput(request, plan.modelInfo) : request
  if (checks.tools) toolNames(projected, plan.modelInfo)
  options.signal?.throwIfAborted()
  input.onDispatch()
  return checks.replay
    ? adapterHooks.projectReplayForAdapter(projected, adapter, input.registeredAdapter) : projected
}

export async function openAdapter(input: AdapterStreamInput): Promise<OpenAdapter> {
  const { options, context, prepared } = input
  try {
    options.signal?.throwIfAborted()
    const registration = prepared?.registration ?? input.registration(options.provider)
    const { adapter } = registration
    const plan = prepared ? bound(options, prepared) : resolved(input, registration,
      await adapter.prepareCall(options.provider, options.model, options.signal, context))
    const replay = project(input, adapter, plan)
    const source = plan.dispatch(replay, context)[Symbol.asyncIterator]()
    // The first next belongs to the dispatch reaction, before step-start can interrupt a retry.
    return { source, signal: options.signal, first: adapterHooks.readAdapterItem(source) }
  } catch (error) {
    return { failure: failureChunk(error, options.signal) }
  }
}

export function takeAdapterItem(opened: OpenAdapter) {
  const first = opened.first
  opened.first = undefined
  return first ?? adapterHooks.readAdapterItem(opened.source!)
}

export async function closeAdapter(iterator: Source) {
  const close = iterator.return?.bind(iterator)
  if (!close) return
  const callbacks = new Map([["close", async () => { await close(); return null }]])
  const task = requireModelRuntime().modelStreamTask('{"kind":"closeAdapter"}')
  if (!await adapterHooks.runRustTask(task, adapterHooks.createRustHost({ callbacks }))) {
    const issue = modelCallPacket<[string, string]>("closeTimeout", {})
    throw new adapterHooks.ModelError(...issue)
  }
}

export async function* bindAdapterStream(input: AdapterStreamInput): AsyncGenerator<StreamChunk> {
  const opened = await openAdapter(input)
  if (opened.failure) yield opened.failure
  try {
    while (opened.source) {
      const item = await takeAdapterItem(opened)
      if (item.done || item.failed) opened.source = undefined
      if (item.done) return
      yield item.failed ? failureChunk(item.value, opened.signal) : item.value
    }
  } finally {
    if (opened.source) await closeAdapter(opened.source)
  }
}
