import { ModelAdapter } from "../../contract/adapter.ts"
import type { RegistryRoutes } from "../../runtime/registry-routes.ts"
import type { RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import type { StreamMiddleware } from "../../plugin/provider-plugin.ts"
import type { ModelRegistry, ModelRegistryOptions } from "../../runtime/registry.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { captureLimit, valueTag, hostError } from "./session-bindings.ts"
import { registryDefaultProbes } from "./history-window.ts"
import { performWire } from "./host-executor.ts"
import { RouteStore } from "./registry-route-store.ts"

type Ports = { state: unknown; store: RouteStore; middleware: StreamMiddleware[]; dispatch: Dispatch }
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

type Dispatch = null | {
  middleware: number; absent: (keyof RuntimeAdapterRegistration)[]
  methods: (keyof ModelAdapter)[]; marker: string
}
const memo = {}

export function bindRunEngineRegistry(options: ModelRegistryOptions, owner: ModelRegistry, hooks: Hooks): unknown {
  const runtime = requireRustRuntime()
  const { maxCatalogModels: models, maxCatalogBytes: bytes, observation, defaults: supplied, observationResource: identity } = options
  const empty = {}
  return runtime.coreJsGlue("runEffects", ["constructRegistry", {
    empty, supplied, identity, observation, owner, registries, runtime, RouteStore, hostError, memo, performWire,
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

// The receipt describes which live host identities are needed. Re-read
// them on lookup because middleware and adapter methods can change.
function resolvePort(registry: ModelRegistry, provider: string) {
  const ports = registries.get(registry)
  const selectors = ports?.dispatch
  if (!ports || !selectors || ports.middleware.length !== selectors.middleware) return
  const registration = ports.store.get(provider)
  if (!registration) return
  for (const key of selectors.absent) if (registration[key] !== undefined) return
  return { ports, registration, selectors }
}

export function runEngineAdapter(registry: ModelRegistry, provider: string): ModelAdapter | undefined {
  const port = resolvePort(registry, provider)
  if (!port) return
  const adapter = port.registration.adapter
  for (const key of port.selectors.methods) if (adapter[key] !== ModelAdapter.prototype[key]) return
  return adapter
}

export function transportRegistration(registry: ModelRegistry, provider: string) {
  const port = resolvePort(registry, provider)
  if (!port) return
  const { registration, ports, selectors } = port
  const prototype = Object.getPrototypeOf(registration.adapter) as object | null
  const marker = Symbol.for(selectors.marker)
  if (!prototype || Object.getOwnPropertyDescriptor(prototype, marker)?.value !== true) return undefined
  const state = ports.state as Pick<import("../../runtime/model-stream.ts").AdapterStreamInput, "maxCatalogBytes" | "defaults">
  return { registration, state, store: ports.store }
}
