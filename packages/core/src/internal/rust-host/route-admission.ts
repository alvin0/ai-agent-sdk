import type { ModelAdapter } from '../../contract/adapter.ts'
import type { AdapterRegistrationHandle } from '../../plugin/provider-plugin.ts'
import type { RegistryAdapterStore } from '../../runtime/registry-topology.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'

// Use the host iterator and call expressions for engine diagnostics, without
// probing Symbol.iterator or the adapter callbacks a second time.
function* routeValues(next: readonly string[]) {
  for (const provider of next) yield provider
}
function retryPolicy(adapter: ModelAdapter, provider: string) {
  return adapter.providerRetryPolicy(provider)
}
function providerInfo(read: ModelAdapter['providerInfo'], adapter: ModelAdapter, provider: string) {
  return Reflect.apply(read, adapter, [provider])
}

export function routeState(adapters: RegistryAdapterStore | undefined, hooks: object) {
  return requireRustRuntime().coreJsGlue('registryRoutes',
    ['create', adapters, { ...hooks, routeValues, retryPolicy, providerInfo }])
}

export function registerRoutes(providers: readonly string[], adapter: ModelAdapter, state: unknown) {
  return requireRustRuntime().coreJsGlue('registryRoutes',
    ['register', state, providers, adapter]) as AdapterRegistrationHandle
}
