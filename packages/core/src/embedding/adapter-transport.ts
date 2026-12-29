import type { EmbeddingAdapter, PrepareEmbeddingOptions, PreparedEmbeddingCall } from './adapter.ts'
import { unknownEmbeddingModel, type ResolvedEmbeddingModelInfo } from './catalog.ts'
import { resolveBatchLimits } from './limits.ts'
import { fixedProjection } from './prepare-fixed.ts'
import { deriveSpaceId } from './profile.ts'
import type { EmbeddingBatchRequest } from './request.ts'

export function resolveModel(provider: string, model: string, _signal?: AbortSignal)
  : Promise<ResolvedEmbeddingModelInfo> {
  return Promise.resolve(unknownEmbeddingModel(provider, model))
}

/** Capture a single adapter generation, keeping both receiver and optional invocation context. */
export async function prepare(adapter: EmbeddingAdapter, ...args: Parameters<EmbeddingAdapter['prepareEmbeddingCall']>)
  : Promise<PreparedEmbeddingCall> {
  const [provider, id, options, signal, context] = args
  const resolve = adapter.resolveEmbeddingModel
  const model = await Reflect.apply(resolve, adapter, [provider, id, signal])
  const profile = adapter.embeddingProfile
  const projection = fixedProjection(args, resolve, profile) ??
    resolveProjection(() => Reflect.apply(profile, adapter, [model, options]), model, options)
  return Object.freeze({
    model,
    ...projection,
    embedBatch: (batch: EmbeddingBatchRequest, invocation = context) => adapter.embedBatch(batch, invocation),
  })
}

function resolveProjection(read: () => PreparedEmbeddingCall['profile'], model: ResolvedEmbeddingModelInfo,
  options: PrepareEmbeddingOptions) {
  const profile = read()
  return { profile, spaceId: deriveSpaceId(profile), limits: resolveBatchLimits(model, options.limits) }
}
