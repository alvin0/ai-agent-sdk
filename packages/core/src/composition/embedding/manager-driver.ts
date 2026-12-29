import type { EmbeddingModelHandle } from '../../embedding/handle.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import { createEmbeddingModelHandle } from './handle.ts'
import type { EmbeddingHandleOptions } from './handle-types.ts'
import { captureHandleOptions, embeddingConfigurationError } from './manager-options.ts'
import type { RuntimeEmbeddingDependencies } from './manager.ts'
import { embeddingState } from './state.ts'

function option(value: unknown) { return value === undefined ? null : scalar(value) ?? false }

type Lookup = [key: string | null, id: number | null]

/** Only live objects and their opaque references stay here. Rust owns the key, hits and eviction order. */
export class RuntimeEmbeddingHost {
  readonly #handles = new Map<number, EmbeddingModelHandle>()
  readonly #references = new WeakMap<object, string>()
  readonly #apply: ReturnType<typeof embeddingState>
  readonly #unsubscribe: () => void
  readonly #dependencies: Omit<RuntimeEmbeddingDependencies, 'options'>

  constructor(dependencies: RuntimeEmbeddingDependencies) {
    const { operations, registry, context, observation, resource, options } = dependencies
    this.#dependencies = { operations, registry, ...context === undefined ? {} : { context },
      ...observation === undefined ? {} : { observation }, ...resource === undefined ? {} : { resource } }
    const capacity = compositionPolicy<number>('embeddingHandleCapacity', option(options?.maxCachedHandles), undefined,
      fault => embeddingConfigurationError(fault.message))
    this.#apply = embeddingState(capacity)
    this.#unsubscribe = registry.onAdaptersUpdated(() => { this.#clear() })
  }

  #clear() {
    this.#apply('clear')
    this.#handles.clear()
  }

  #reference(value: unknown, method: boolean) {
    if (method && value === undefined) return null
    if (typeof value !== 'function' && (method || !value || typeof value !== 'object')) return false
    const previous = this.#references.get(value)
    if (previous) return previous
    const id = this.#apply<number>('allocate')
    const key = 'ref-' + id
    this.#references.set(value, key)
    return key
  }

  #lookup(options: EmbeddingHandleOptions) {
    const { provider, model, dimensions, truncation, expectedSpace, concurrency, batchLimits: limits,
      cache, compatibilityIdentity, fallback } = options
    const bounds = limits && [option(limits.maxItems), option(limits.maxTokens), option(limits.maxBytes),
      this.#reference(limits.estimateTokens, true)]
    const store = cache && [option(cache.scope), this.#reference(cache.store, false)]
    const group = fallback && Array.from(fallback, entry => entry === undefined ? false :
      [option(entry.model), option(entry.compatibilityIdentity)])
    return this.#apply<Lookup>('find', [provider, model, option(dimensions), option(truncation), option(expectedSpace),
      option(concurrency), bounds, store, option(compatibilityIdentity), group])
  }

  model(value: unknown): EmbeddingModelHandle {
    const { operations, registry, ...ports } = this.#dependencies
    operations.assertActive()
    const options = captureHandleOptions(value)
    const [key, id] = this.#lookup(options)
    if (id !== null) return this.#handles.get(id)!
    const registration = registry.resolve(options.provider, options.model)
    const handle = createEmbeddingModelHandle({
      operations, adapter: registration.adapter, options,
      ...registration.retryPolicy === undefined ? {} : { retryPolicy: registration.retryPolicy },
      ...ports,
    })
    if (key !== null) {
      const [slot, evicted] = this.#apply<[number, number]>('remember', key)
      this.#handles.delete(evicted)
      this.#handles.set(slot, handle)
    }
    return handle
  }

  get cachedHandleCount(): number { return this.#apply('size') }

  dispose(): void {
    if (this.#apply('dispose')) {
      const unsubscribe = this.#unsubscribe
      unsubscribe()
      this.#clear()
    }
  }
}
