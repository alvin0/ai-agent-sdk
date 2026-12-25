import type { RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import type { RegistryAdapterStore } from "../../runtime/registry-topology.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

function routeKey(route: string & { isWellFormed?(): boolean }): string {
  // The binding accepts Unicode strings. Preserve every JavaScript code unit in exceptional keys.
  const valid = route.isWellFormed?.() ?? !/[\uD800-\uDFFF]/u.test(route)
  return valid && !route.startsWith("\0") ? route : "\0" + JSON.stringify(route)
}

interface Slots {
  registrations: Map<number, RuntimeAdapterRegistration>
  topology: { get(name: string): number }
}

export interface RouteStore extends RegistryAdapterStore {
  retry?: RuntimeAdapterRegistration["retryPolicy"]
  exchange(owned: Set<string>, rows: RuntimeAdapterRegistration[], facts: number[]): number
}

export function RouteStore(runtime: ReturnType<typeof requireRustRuntime>, retry?: RouteStore["retry"]): RouteStore {
  return runtime.coreJsGlue("hostHelpers", ["routeStore", [runtime, retry], {
    routeKey, contains: (rows: RuntimeAdapterRegistration[], key: unknown) => rows.some(row => row.provider.id === key),
    /** Rust gives the slot of a name. The map holds the registration of that slot. */
    find(this: Slots, route: string) { return this.registrations.get(this.topology.get(routeKey(route))) },
  }]) as RouteStore
}

export function createNamedRegistryAdapterStore(): RouteStore {
  return RouteStore(requireRustRuntime())
}
