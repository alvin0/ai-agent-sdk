import type { PreparedEmbeddingCall } from '../../embedding/adapter.ts'
import type { EmbedManyInput, EmbedOneInput, EmbeddingModelHandle } from '../../embedding/handle.ts'
import type { EmbeddingSpaceId } from '../../embedding/profile.ts'
import { effectReceipt } from '../../internal/rust-host/run-effect-binding.ts'
import { resolveEmbeddingCache } from './cache.ts'
import { terminal } from './call-batch.ts'
import { runPrepared } from './call-loop.ts'
import type { Call, Defaults } from './call-packet.ts'
import type { EmbeddingHandleDependencies } from './handle-types.ts'
import { captureEmbeddingItems, embeddingFault } from './input-host.ts'
import { resolveEmbeddingConcurrency } from './limiter.ts'
import { embeddingConfigurationError } from './manager-options.ts'
import { beginEmbeddingCallObservation } from './observation.ts'

function snapshot(source: PreparedEmbeddingCall): PreparedEmbeddingCall {
  const { profile, spaceId, model, limits } = source
  return { profile, spaceId, model, limits, embedBatch: (request, context) => source.embedBatch(request, context) }
}

export function embeddingHandle(dependencies: EmbeddingHandleDependencies): EmbeddingModelHandle {
  const { options: source, adapter, operations, retryPolicy } = dependencies
  const { provider: route, model: name, dimensions, batchLimits, cache: storage, expectedSpace,
    truncation: requested, concurrency: parallelism, compatibilityIdentity, fallback } = source
  const options = { provider: route, model: name, dimensions, expectedSpace, truncation: requested,
    concurrency: parallelism, compatibilityIdentity, fallback,
    batchLimits: typeof batchLimits === 'object' && batchLimits !== null ? { ...batchLimits } : batchLimits,
    cache: storage == null ? storage : { scope: storage.scope, store: storage.store },
  }
  const defaults = effectReceipt<Defaults>(
    'embedding', 'defaults', options, resolveEmbeddingConcurrency, embeddingConfigurationError, embeddingFault,
    resolveEmbeddingCache,
  )
  const { provider, model } = defaults
  async function execute(purpose: EmbedOneInput['purpose'], values: EmbedManyInput['values'],
    signal: AbortSignal | undefined, expected: EmbeddingSpaceId | undefined) {
    const items = captureEmbeddingItems(values)
    const observation = beginEmbeddingCallObservation({ route: provider, model, purpose, itemCount: items.length },
      dependencies)
    const evidence: Call['evidence'] = { cacheHits: 0, providerAttempts: 0 }
    try {
      const config = signal === undefined ? {} : { signal }
      const outcome = await operations.execute('embedding-call', config, async lease => {
        const prepared = await adapter.prepareEmbeddingCall(provider, model, {
          ...dimensions === undefined ? {} : { dimensions },
          ...options.batchLimits === undefined ? {} : { limits: options.batchLimits },
        }, lease.signal, observation.context)
        return runPrepared({
          fixed: defaults, dimensions, purpose, expected, items, prepared: snapshot(prepared),
          signal: lease.signal, retry: retryPolicy, observation, evidence,
        })
      })
      observation.end({ status: 'success', ...evidence })
      return outcome
    } catch (error) {
      try { observation.end({ status: terminal(error), ...evidence, error }) } catch { /* Preserve the call error. */ }
      throw error
    }
  }
  return Object.freeze({
    async embed(input: EmbedOneInput) {
      const { vectors, ...rest } = await execute(input.purpose, [input.value], input.signal,
        input.expectedSpace ?? expectedSpace)
      return Object.freeze({ embedding: vectors[0]!, ...rest })
    },
    async embedMany(input: EmbedManyInput) {
      const { vectors, ...rest } = await execute(input.purpose, input.values, input.signal,
        input.expectedSpace ?? expectedSpace)
      return Object.freeze({ embeddings: Object.freeze(vectors), ...rest })
    },
  })
}
