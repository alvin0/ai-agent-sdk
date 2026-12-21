import type { ModelAdapter } from '../../contract/adapter.ts'
import type { RuntimeAdapterRegistration } from '../../runtime/model-stream.ts'
import type { RegistryAdapterStore } from '../../runtime/registry-topology.ts'
import type { RouteStore } from './registry-route-store.ts'

interface Hooks {
  createRegistryAdapterStore(): RegistryAdapterStore
  ModelError: typeof import('../../errors/model-error.ts').ModelError
  defaultProviderInfo: ModelAdapter['providerInfo']
  resolveRetryPolicy: typeof import('../../contract/retry-policy.ts').resolveRetryPolicy
}

export function routeState(adapters: RegistryAdapterStore | undefined, hooks: Hooks) {
  return { adapters: (adapters ?? hooks.createRegistryAdapterStore()) as RouteStore,
    plugins: new Map(), listeners: new Set<() => void>(), hooks }
}

type State = ReturnType<typeof routeState>

// Iterate at the host so iterator close and reentrant adapter effects occur in
// source order. Only the completed set of capability slots is published.
export function registerRoutes(providers: readonly string[], adapter: ModelAdapter, state: unknown) {
  let live: { routes: State; adapter: ModelAdapter } | undefined = { routes: state as State, adapter }
  const { ModelError } = live.routes.hooks
  if (providers.length === 0) throw new ModelError('an adapter must register at least one provider route', 'INVALID_ADAPTER')
  const owned = new Set<string>()
  function exchange({routes, adapter}: { routes: State; adapter: ModelAdapter }, next: readonly string[]) {
    const { adapters, hooks, listeners } = routes
    const unique = new Set<string>()
    const rows: RuntimeAdapterRegistration[] = []
    const facts: number[] = []
    function reject(provider: string): never {
      switch (adapters.exchange(owned, [], facts)) {
        case 1: throw new ModelError('adapter provider route names must be non-empty strings', 'INVALID_ADAPTER')
        case 2: throw new ModelError(`an adapter for provider route "${provider}" is already registered`, 'DUPLICATE_ADAPTER')
        case 3: throw new ModelError(
          `adapter metadata for route "${provider}" must preserve its id and carry a non-empty name`, 'INVALID_ADAPTER')
        default: throw new Error('Invalid route admission result')
      }
    }
    for (const provider of next) {
      // Short-circuit before reading the next user getter. Rust consumes
      // the partially populated row on failure, or the whole batch on commit.
      let bits = Number(typeof provider === 'string' && provider.length !== 0)
      if (bits) bits |= Number(unique.has(provider)) << 1
      if (bits === 1 && adapters.has(provider)) bits |= 4 | Number(owned.has(provider)) << 3
      if (bits !== 1 && bits !== 13) {
        facts.push(bits)
        reject(provider)
      }
      const read = adapter.providerInfo
      const info = read === hooks.defaultProviderInfo ? { id: provider, name: provider } : Reflect.apply(read, adapter, [provider])
      if (read !== hooks.defaultProviderInfo && (typeof info.id !== 'string' || info.id !== provider
        || typeof info.name !== 'string' || info.name.length === 0)) {
        facts.push(bits)
        reject(provider)
      }
      facts.push(bits | 16)
      unique.add(provider)
      const metadata = { id: info.id, name: info.name }
      const policy = adapter.providerRetryPolicy(provider)
      const retryPolicy = policy ?? (adapters.retry ? Object.freeze({ ...adapters.retry })
        : hooks.resolveRetryPolicy(undefined, `provider "${provider}" retryPolicy`))
      rows.push({ adapter, provider: metadata, retryPolicy })
    }
    if (adapters.exchange(owned, rows, facts)) throw new Error('Invalid route admission result')
    for (const listener of Array.from(listeners)) {
      try { listener() } catch { /* Subscriber failures cannot undo a committed registration. */ }
    }
  }
  exchange(live, providers)
  function release() {
    if (!live) return
    const routes = live
    live = undefined
    exchange(routes, [])
  }
  release.replace = (next: readonly string[]) => {
    if (!live) throw new ModelError('a disposed adapter registration cannot replace its routes', 'REGISTRATION_DISPOSED')
    exchange(live, next)
  }
  return release
}
