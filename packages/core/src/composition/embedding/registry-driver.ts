import type { ProviderInfo } from '../../contract/model-info.ts'
import type { EmbeddingAdapter } from '../../embedding/adapter.ts'
import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import type { PolicyFault } from '../../internal/rust-host/policy.ts'
import type { AdapterRegistrationHandle } from '../../plugin/provider-plugin.ts'
import { embeddingFault } from './input-host.ts'
import type { EmbeddingProviderRegistrar } from './plugin-types.ts'
import type { EmbeddingRegistration } from './registry.ts'
import { embeddingState } from './state.ts'

type State = ReturnType<typeof embeddingState>
type Models = readonly string[] | null
type Entries = Map<string, EmbeddingRegistration>
interface Owner { id: number; models: Models; adapter: EmbeddingAdapter }

function registrationError(fault: PolicyFault) { return new AgentSdkError(fault.message, fault.code!) }

function next(cursor: Iterator<string>) {
  const row = cursor.next()
  if (!row.done) return { value: scalar(row.value) }
  return null
}

function list(values: readonly string[] | undefined) {
  let cursor: Iterator<string>
  return compositionPolicy<Models>('embeddingModels', null, action => {
    if (action === 'nextModel') return next(cursor)
    if (values === undefined) return null
    if (!Array.isArray(values) || !values.length) return false
    cursor = values[Symbol.iterator]()
    return true
  }, registrationError)
}

function readProvider(owner: Owner, entries: Entries) {
  const { adapter, models } = owner
  let info: ProviderInfo
  return (action: string, route: string) => {
    switch (action) {
      case 'provider':
        info = adapter.providerInfo(route)
        return info !== null && typeof info === 'object'
      case 'providerId': return scalar(info.id)
      case 'providerNameType': return typeof info.name === 'string'
      case 'providerNameLength': return info.name.length
      default: {
        const retryPolicy = adapter.providerRetryPolicy(route)
        const provider = Object.freeze({ id: info.id, name: info.name })
        entries.set(route, Object.freeze({
          route, provider, adapter,
          ...retryPolicy === undefined ? {} : { retryPolicy },
          ...models === null ? {} : { models: Object.freeze(models) },
        }))
        return null
      }
    }
  }
}

function hasDispatch(adapter: EmbeddingAdapter) {
  return adapter !== null && typeof adapter === 'object' && typeof adapter.embedBatch === 'function'
}

function capture(apply: State, owner: Owner, routes: readonly string[],
  { commit, entries }: { commit: (topology: unknown) => void; entries: Entries }) {
  const { adapter, id } = owner
  const metadata = readProvider(owner, entries)
  let cursor: Iterator<string>
  return (action: string, field: unknown) => {
    switch (action) {
      case 'disposed': return !apply('registered', id)
      case 'routeList': return Array.isArray(routes) && routes.length > 0
      case 'adapter':
        if (!hasDispatch(adapter)) return false
        cursor = routes[Symbol.iterator]()
        return true
      case 'nextRoute': return next(cursor)
      case 'topology': return apply('topology')
      case 'commit': commit(field); return null
      default: return metadata(action, field as string)
    }
  }
}

/** Publish host references only when the core has admitted the complete route set. */
export class EmbeddingRegistryHost implements EmbeddingProviderRegistrar {
  readonly #apply = embeddingState()
  readonly #entries = new Map<number, Entries>()
  readonly #listeners = new Map<number, () => void>()
  readonly #ids = new WeakMap<() => void, number>()

  #publish(topology: unknown) {
    const ids = this.#apply<number[]>('publish', topology)
    const listeners = ids.map(id => this.#listeners.get(id)!)
    for (const listener of listeners) {
      try { listener() } catch { /* A faulty subscriber cannot roll back publication. */ }
    }
  }

  #install(owner: Owner, routes: readonly string[], replace: boolean) {
    const { id, models } = owner
    const entries: Entries = new Map()
    const commit = (topology: unknown) => {
      this.#entries.set(id, entries)
      this.#publish(topology)
    }
    const read = capture(this.#apply, owner, routes, { commit, entries })
    compositionPolicy('embeddingRegistration', { id, models, replace }, read, registrationError)
  }

  registerEmbeddingAdapter(routes: readonly string[], adapter: EmbeddingAdapter,
    modelList?: readonly string[]): AdapterRegistrationHandle {
    const models = list(modelList)
    const id = this.#apply<number>('allocate')
    const owner = { adapter, models, id }
    this.#install(owner, routes, false)
    const dispose = () => {
      compositionPolicy('embeddingDispose', id, (action, topology) => {
        if (action === 'topology') return this.#apply('topology')
        this.#entries.delete(id)
        this.#publish(topology)
        return null
      })
    }
    dispose.replace = (routes: readonly string[]) => this.#install(owner, routes, true)
    return dispose
  }

  resolve(route: string, model: string): EmbeddingRegistration {
    const row = this.#apply<{ id: number } | null>('resolve', { route: scalar(route), model: scalar(model) })
    const entry = row && this.#entries.get(row.id)?.get(route)
    if (!entry) {
      return compositionPolicy('embeddingMissing', null, field => {
        const item = field === 'route' ? route : model
        return [String(item), typeof item === 'string']
      }, embeddingFault)
    }
    const { models, provider } = entry
    return Object.freeze({ ...entry, provider: { ...provider },
      ...models === undefined ? {} : { models: Object.freeze([...models]) } })
  }

  hasRoute(route: string): boolean { return this.#apply('hasRoute', scalar(route)) }
  listRoutes(): readonly string[] { return Object.freeze(this.#apply<string[]>('routes')) }

  onAdaptersUpdated(listener: () => void): () => void {
    const id = this.#ids.get(listener) ?? this.#apply<number>('allocate')
    this.#ids.set(listener, id)
    this.#listeners.set(id, listener)
    this.#apply('subscribe', id)
    return () => { this.#apply('unsubscribe', id); this.#listeners.delete(id) }
  }
}
