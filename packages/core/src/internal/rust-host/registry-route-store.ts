import type { RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import type { RegistryAdapterStore } from "../../runtime/registry-topology.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

function routeKey(route: string & { isWellFormed?(): boolean }): string {
  // The binding accepts Unicode strings. Preserve every JavaScript code unit in exceptional keys.
  const valid = route.isWellFormed?.() ?? !/[\uD800-\uDFFF]/u.test(route)
  return valid && !route.startsWith("\0") ? route : "\0" + JSON.stringify(route)
}

export interface RouteStore extends RegistryAdapterStore {
  retry?: RuntimeAdapterRegistration["retryPolicy"]
  exchange(owned: Set<string>, rows: RuntimeAdapterRegistration[], facts: number[]): number
}

export function RouteStore(runtime: ReturnType<typeof requireRustRuntime>, retry?: RouteStore["retry"]): RouteStore {
  return runtime.coreJsGlue("hostHelpers", ["routeStore", [runtime, retry], {
    routeKey, contains: (rows: RuntimeAdapterRegistration[], key: unknown) => rows.some(row => row.provider.id === key),
  }]) as RouteStore
}

export function createNamedRegistryAdapterStore(): RouteStore {
  return RouteStore(requireRustRuntime())
}
