import { ModelAdapter } from "../../contract/adapter.ts"
import type { RegistryRoutes } from "../../runtime/registry-routes.ts"
import type { RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import type { ModelRegistry, ModelRegistryOptions } from "../../runtime/registry.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { captureLimit, valueTag, hostError } from "./session-bindings.ts"
import { registryDefaultProbes } from "./history-window.ts"
import { performWire } from "./host-executor.ts"
import { RouteStore } from "./registry-route-store.ts"

interface Ports {
  store: RouteStore
  dispatch: unknown
  adapter(ports: Ports, provider: string, base: typeof ModelAdapter): ModelAdapter | undefined
  transport(ports: Ports, provider: string): {
    registration: RuntimeAdapterRegistration; store: RouteStore
    state: Pick<import("../../runtime/model-stream.ts").AdapterStreamInput, "maxCatalogBytes" | "defaults">
  } | undefined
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

export function runEngineAdapter(registry: ModelRegistry, provider: string): ModelAdapter | undefined {
  const ports = registries.get(registry)
  return ports?.adapter(ports, provider, ModelAdapter)
}

export function transportRegistration(registry: ModelRegistry, provider: string) {
  const ports = registries.get(registry)
  return ports?.transport(ports, provider)
}
