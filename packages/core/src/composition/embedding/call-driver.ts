import { callUser, performWire } from '../../internal/rust-host/host-executor.ts'
import { effectReceipt } from '../../internal/rust-host/run-effect-binding.ts'
import type { EmbeddingManyResult } from '../../embedding/result.ts'
import { createRustHost, runRustTask } from '../../internal/rust-host/index.ts'
import { awaitProviderEffect } from '../../internal/rust-host/http-effects.ts'
import type { RunRustTaskOptions } from '../../internal/rust-host/executor.ts'
import type { PreparedEmbeddingCall } from '../../embedding/adapter.ts'
import { EmbeddingError } from '../../embedding/errors.ts'
import type { EmbedManyInput, EmbedOneInput, EmbeddingModelHandle } from '../../embedding/handle.ts'
import { estimateTokens } from '../../embedding/limits.ts'
import type { EmbeddingSpaceId } from '../../embedding/profile.ts'
import { requireEmbeddingRuntime } from '../../embedding/rust.ts'
import { validateBatchResult, validatePreDispatch } from '../../embedding/validation.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import { embeddingCacheKey, readEmbeddingCacheEntry, resolveEmbeddingCache, writeEmbeddingCacheEntry } from './cache.ts'
import type { EmbeddingHandleDependencies } from './handle-types.ts'
import { captureEmbeddingItems, embeddingFault } from './input-host.ts'
import { resolveEmbeddingConcurrency } from './limiter.ts'
import { normalizeModelFailure } from '../../errors/failure.ts'
import { beginEmbeddingCallObservation } from './observation.ts'
import { scratch, encoder } from './planner-host.ts'
import { embeddingRetryDispatcher } from './retry-host.ts'
import { embeddingConfigurationError } from './manager-options.ts'
import { embeddingState } from './state.ts'
import { truncationWarnings, usageWarning } from './usage-host.ts'

export function embeddingHandle(dependencies: EmbeddingHandleDependencies): EmbeddingModelHandle {
  const { options: source, adapter, operations, retryPolicy } = dependencies
  const { provider: route, model: name, dimensions, batchLimits, cache: storage, expectedSpace,
    truncation: requested, concurrency: parallelism, compatibilityIdentity, fallback } = source
  const options = { provider: route, model: name, dimensions, expectedSpace, truncation: requested,
    concurrency: parallelism, compatibilityIdentity, fallback,
    batchLimits: typeof batchLimits === 'object' && batchLimits !== null ? { ...batchLimits } : batchLimits,
    cache: storage == null ? storage : { scope: storage.scope, store: storage.store },
  }
  const defaults = effectReceipt<{ provider: string; model: string }>(
    'embedding', 'defaults', options, resolveEmbeddingConcurrency, embeddingConfigurationError, embeddingFault,
    resolveEmbeddingCache,
  )
  type Ports = { spaceId?: EmbeddingSpaceId; signal?: AbortSignal }
  const capabilities = {
    ...defaults, dimensions, batchLimits: options.batchLimits, options, dependencies, retryPolicy,
    captureEmbeddingItems, embeddingState, get beginEmbeddingCallObservation() { return beginEmbeddingCallObservation },
    usageWarning,
    batchCallback: (embed: PreparedEmbeddingCall['embedBatch'], receiver: PreparedEmbeddingCall) =>
      (...args: Parameters<typeof embed>) => Reflect.apply(embed, receiver, args),
    prepareEmbeddingCall: (...args: Parameters<typeof adapter.prepareEmbeddingCall>) => callUser(
      adapter.prepareEmbeddingCall, adapter, ...args),
    embeddingRetryDispatcher, estimateTokens, validatePreDispatch, validateBatchResult,
    truncationWarnings, embeddingCacheKey, readEmbeddingCacheEntry, writeEmbeddingCacheEntry, normalizeModelFailure,
    scratch, encoder, compositionPolicy, embeddingFault,
    async drive(config: { signal?: AbortSignal }, ports: Ports) {
      return operations.execute('embedding-call', config, async lease => {
        ports.signal = lease.signal
        const host = createRustHost()
        const task = requireEmbeddingRuntime().embeddingCall!('{"operation":"embed","lease":true}', host.sync)
        const taskOptions: RunRustTaskOptions & { awaitProviderEffect: typeof awaitProviderEffect; ports: typeof ports;
          performWire: typeof performWire } = {
          awaitProviderEffect, ports, performWire,
          signal: lease.signal,
          settleAfterAbort: true,
          rehydrateEmbeddingError(value) {
            return effectReceipt('embedding', 'error', { fault: value, provider: defaults.provider,
              model: defaults.model, spaceId: ports.spaceId, EmbeddingError })
          },
        }
        const outcome = await runRustTask(task, host, taskOptions)
        return effectReceipt<Omit<EmbeddingManyResult, 'embeddings'> & { vectors: EmbeddingManyResult['embeddings'] }>(
          'embedding', 'result', Object.assign(ports, { outcome }))
      })
    }
  }
  return Object.freeze({
    async embed(input: EmbedOneInput) {
      const { purpose, value, signal, expectedSpace } = input
      return effectReceipt<Awaited<ReturnType<EmbeddingModelHandle['embed']>>>(
        'embedding', 'execute', { ...capabilities, purpose }, performWire, signal, true, expectedSpace, [value])
    },
    async embedMany(input: EmbedManyInput) {
      const { purpose, values, signal, expectedSpace } = input
      return effectReceipt<EmbeddingManyResult>('embedding', 'execute', { ...capabilities, purpose }, performWire,
        signal, false, expectedSpace, values)
    },
  })
}
