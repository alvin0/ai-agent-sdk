import type { ProviderInfo } from '../../contract/model-info.ts'
import { ModelError } from '../../errors/model-error.ts'
import type { ModelProviderPlugin, StreamMiddleware } from '../../plugin/provider-plugin.ts'
import type { RuntimeAdapterRegistration } from '../../runtime/model-stream.ts'
import type { PluginInstallationHost } from '../../runtime/registry-plugin.ts'
import { registrationPlan, type RegistrationPlan } from '../../runtime/registry-plan.ts'
import { modelRuntimePolicy } from '../../runtime/require-runtime.ts'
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

type Hooks = {
  installProviderPlugin: typeof import('../../runtime/registry-plugin.ts').installProviderPlugin
  validateAdapterInfo: typeof import('../../runtime/registry-support.ts').validateAdapterInfo
  resolveRetryPolicy: typeof import('../../contract/retry-policy.ts').resolveRetryPolicy
  defaultProviderInfo: ModelAdapter['providerInfo']
}
type State = Pick<PluginInstallationHost, 'adapters' | 'plugins'> & { listeners: Set<() => void>; hooks: Hooks }

function admit(provider: string, unique: Set<string>, state: State, owned: ReadonlySet<string>) {
  const nonempty = typeof provider === 'string' && provider !== ''
  const duplicate = nonempty && unique.has(provider)
  const occupied = nonempty && !duplicate && state.adapters.has(provider) && !owned.has(provider)
  modelRuntimePolicy('registrationRoute', { nonempty, duplicate, occupied }, undefined, fault => {
    const message = fault.name === 'RouteConflict'
      ? `an adapter for provider route "${provider}" is already registered` : fault.message
    return new ModelError(message, fault.code!)
  })
}

// Only a complete match consumes the catalog grant. A getter may change between
// the type probe, comparison and copy, so all three reads remain observable.
function metadata(adapter: ModelAdapter, provider: string, hooks: Hooks, plan?: RegistrationPlan) {
  const read = adapter.providerInfo
  if (read === hooks.defaultProviderInfo) return { id: provider, name: provider }
  const info = providerInfo(read, adapter, provider)
  if (!plan) hooks.validateAdapterInfo(provider, info)
  else if (!matches(info, provider, plan)) {
    modelRuntimePolicy('invalidAdapterMetadata', provider, undefined,
      fault => new ModelError(fault.message, fault.code!))
  }
  return { id: info.id, name: info.name }
}

function matches(info: ProviderInfo, route: string, plan: RegistrationPlan) {
  return typeof info.id === 'string' && info.id === route && typeof info.name === 'string'
    && info.name.length !== plan.invalidNameLength
}

function preparation(state: State, plan?: RegistrationPlan): PluginInstallationHost['prepareRoutes'] {
  const { hooks } = state
  return (routes, adapter, owned, owner) => {
    const unique = new Set<string>()
    const rows: RuntimeAdapterRegistration[] = []
    for (const route of routes) {
      if (routes !== plan?.routes || state.adapters.has(route)) admit(route, unique, state, owned)
      const provider = metadata(adapter, route, hooks, plan)
      unique.add(route)
      const policy = retryPolicy(adapter, route)
        ?? hooks.resolveRetryPolicy(undefined, `provider "${route}" retryPolicy`)
      rows.push({ adapter, provider, ...owner, retryPolicy: policy })
    }
    return rows
  }
}

export function installRoutes(plugin: ModelProviderPlugin, middleware: StreamMiddleware[], input: unknown) {
  const state = input as State
  const { adapters, plugins, listeners, hooks } = state
  return hooks.installProviderPlugin(plugin, {
    adapters, plugins, middleware, prepareRoutes: preparation(state, registrationPlan(plugin)),
    emitAdaptersUpdated() {
      for (const listener of [...listeners]) {
        try { listener() } catch { /* Subscribers are isolated from publication. */ }
      }
    },
  })
}
