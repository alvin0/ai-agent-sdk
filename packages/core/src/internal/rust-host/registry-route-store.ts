import type { RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import type { RegistryAdapterStore } from "../../runtime/registry-topology.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

function routeKey(route: string & { isWellFormed?(): boolean }): string {
  // The binding accepts Unicode strings. Preserve every JavaScript code unit in exceptional keys.
  const valid = route.isWellFormed?.() ?? !/[\uD800-\uDFFF]/u.test(route)
  return valid && !route.startsWith("\0") ? route : "\0" + JSON.stringify(route)
}

interface Slots {
  opaque: Map<unknown, string> | undefined
  registrations: Map<number, RuntimeAdapterRegistration>
  topology: { get(name: string): number }
}

export interface RouteStore extends RegistryAdapterStore {
  retry?: RuntimeAdapterRegistration["retryPolicy"]
  exchange(owned: Set<string>, rows: RuntimeAdapterRegistration[], facts: number[]): number
}

export function RouteStore(runtime: ReturnType<typeof requireRustRuntime>, retry?: RouteStore["retry"]): RouteStore {
  const created = runtime.coreJsGlue("hostHelpers", ["routeStore", [runtime, retry], {
    routeKey, contains: (rows: RuntimeAdapterRegistration[], key: unknown) => rows.some(row => row.provider.id === key),
  }]) as RouteStore & { routes: Slots }
  const slots = created.routes
  function slot(route: string) {
    const key = typeof route === "string" ? routeKey(route) : slots.opaque?.get(route)
    return key === undefined ? undefined : slots.topology.get(key)
  }
  return Object.assign(created, {
    get(route: string) {
      const id = slot(route)
      return id === undefined ? undefined : slots.registrations.get(id)
    },
    has(route: string) {
      const id = slot(route)
      return id !== undefined && slots.registrations.has(id)
    },
  })
}

interface RouteState { adapters: RegistryAdapterStore }

export function findRoute(provider: string, state: unknown) {
  return (state as RouteState).adapters.get(provider)
}

export function hasRoute(provider: string, state: unknown) {
  return (state as RouteState).adapters.has(provider)
}

export function requireRoute(provider: string, state: unknown): RuntimeAdapterRegistration {
  const registration = findRoute(provider, state)
  if (registration !== undefined) return registration
  return requireRustRuntime().coreJsGlue("registryRoutes", ["missing", state, provider]) as never
}

export function createNamedRegistryAdapterStore(): RouteStore {
  return RouteStore(requireRustRuntime())
}
