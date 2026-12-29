import { EMBEDDING_ERROR_CODES, EmbeddingError } from '../../embedding/errors.ts'
import type { EmbeddingCacheOptions } from '../../embedding/handle.ts'
import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import type { Defaults } from './call-packet.ts'
import type { EmbeddingFallbackDeclaration, EmbeddingHandleOptions } from './handle-types.ts'
import { embeddingFault } from './input-host.ts'

export function embeddingConfigurationError(message: string) {
  return new EmbeddingError(message, EMBEDDING_ERROR_CODES.CONFIGURATION_INVALID)
}

function kind(value: unknown) { return value === null ? 'null' : typeof value }
function configuration({ message }: { message: string }) { return embeddingConfigurationError(message) }

type Snapshot = Record<string, unknown>

function readOption(snapshot: Snapshot, source: Snapshot, key: string) {
  if (source[key] === undefined) return 'absent'
  const value = source[key]
  snapshot[key] = value
  return kind(value)
}

function copyGroup(group: readonly EmbeddingFallbackDeclaration[]) {
  return Object.freeze(group.map(entry => {
    if (kind(entry) !== 'object') {
      compositionPolicy('embeddingFallbackEntry', kind(entry), undefined, configuration)
    }
    return Object.freeze({ ...entry })
  }))
}

/** Drive the ordered reads, including the second read of each present optional property. */
export function captureHandleOptions(value: unknown): EmbeddingHandleOptions {
  const source = value as Snapshot
  let group: readonly EmbeddingFallbackDeclaration[] | undefined
  const snapshot: Snapshot = {}
  compositionPolicy('embeddingHandleOptions', kind(value), (action, field) => {
    const key = field as string
    switch (action) {
      case 'fallback':
        group = source.fallback as typeof group
        return kind(group)
      case 'required':
        snapshot[key] = source[key]
        return scalar(snapshot[key]) ?? false
      case 'optional': return readOption(snapshot, source, key)
      case 'clone':
        snapshot[key] = Object.freeze({ ...snapshot[key] as object })
        return null
      case 'compatibilityIdentity':
        if (readOption(snapshot, source, action) === 'absent') return {}
        return { value: scalar(snapshot[action]) ?? false }
      case 'fallbackArray': return Array.isArray(group)
      default:
        snapshot.fallback = copyGroup(group!)
        return null
    }
  }, configuration)
  return Object.freeze(snapshot) as unknown as EmbeddingHandleOptions
}

function cacheFields(cache: EmbeddingCacheOptions | undefined, key: string) {
  switch (key) {
    case 'present': return cache !== undefined
    case 'scope': return scalar(cache!.scope)
    case 'store': return kind(cache!.store) === 'object'
    case 'get': return typeof cache!.store.get === 'function'
    default: return typeof cache!.store.set === 'function'
  }
}

function groupFields(group: readonly EmbeddingFallbackDeclaration[] | undefined) {
  let iterator: Iterator<EmbeddingFallbackDeclaration> | undefined
  let entry: EmbeddingFallbackDeclaration
  return (key: string) => {
    if (key === 'fallback') {
      if (group === undefined) return null
      if (!Array.isArray(group) || !group.length) return false
      iterator = group[Symbol.iterator]()
      return true
    }
    if (key === 'next') {
      const row = iterator!.next()
      if (row.done) return null
      entry = row.value
      return kind(entry) === 'object'
    }
    return scalar(key === 'model' ? entry.model : entry.compatibilityIdentity)
  }
}

type Fixed = Pick<EmbeddingHandleOptions, 'provider' | 'model'> & {
  [K in keyof EmbeddingHandleOptions]?: EmbeddingHandleOptions[K] | undefined
}

export function handleDefaults(options: Fixed): Defaults {
  const { provider, model, truncation, concurrency, cache, batchLimits, compatibilityIdentity, fallback } = options
  const group = groupFields(fallback)
  const fields = {
    provider: scalar(provider), model: scalar(model), truncation: scalar(truncation),
    concurrency: concurrency === undefined ? null : scalar(concurrency) ?? false,
    batchLimits: kind(batchLimits),
    compatibilityIdentity: compatibilityIdentity === undefined ? null : scalar(compatibilityIdentity) ?? false,
    cache: cache !== undefined, fallback: fallback !== undefined,
  }
  const result = compositionPolicy<Defaults>('embeddingHandleDefaults', fields,
    (action, field) => action === 'cache' ? cacheFields(cache, field as string) : group(action),
    embeddingFault)
  return cache === undefined ? result : { ...result, cache }
}
