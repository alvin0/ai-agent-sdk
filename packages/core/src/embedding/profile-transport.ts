import { resolveNumericCapabilities } from '../internal/rust-host/capability-facts.ts'
import { leafPolicy } from '../internal/rust-host/leaf.ts'
import { flatRecord } from '../internal/rust-host/plain.ts'
import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import type { EmbeddingCapability, ResolvedEmbeddingModelInfo } from './catalog.ts'
import type { ResolvedEmbeddingBatchLimits } from './limits.ts'
import type { EmbeddingProfile, EmbeddingProfileInput, EmbeddingSpaceId } from './profile.ts'

type UnknownFields = Omit<ResolvedEmbeddingModelInfo, 'provider' | 'id' | 'name'>

export function descriptor(provider: string, model: string, capabilities: UnknownFields): ResolvedEmbeddingModelInfo {
  return { provider, id: model, name: model, ...capabilities }
}

type Key = 'compatibilityIdentity' | 'representation' | 'defaultDimensions'
function capability(model: ResolvedEmbeddingModelInfo, key: Key) {
  if (model[key].state === 'supported') return (model[key] as { value: unknown }).value
  return undefined
}

export function readProfile(model: ResolvedEmbeddingModelInfo, request: EmbeddingProfileInput): EmbeddingProfile {
  const provider = `${model.provider}`
  const id = `${model.id}`
  const compatibilityIdentity = capability(model, 'compatibilityIdentity')
  const representation = capability(model, 'representation')
  const defaultDimensions = capability(model, 'defaultDimensions')
  const revision = model.modelRevision === undefined ? {} : { modelRevision: model.modelRevision }
  const { dimensions, documentRecipeRevision, queryRecipeRevision, profileRevision } = request
  return leafPolicy('embeddingProfile', {
    provider, id, compatibilityIdentity, representation, defaultDimensions, ...revision,
    dimensions, documentRecipeRevision, queryRecipeRevision, profileRevision,
  })
}

export function readSpace(profile: EmbeddingProfile): EmbeddingSpaceId {
  // Exotic replacement methods and accessors must run in the legacy order.
  if (flatRecord(profile, 'postProcessing')) {
    const { compatibilityIdentity, dimensions, representation, normalization, postProcessing,
      profileRevision } = profile
    const fields = [compatibilityIdentity, String(dimensions), representation, normalization, profileRevision]
    if (postProcessing !== undefined) fields.push(postProcessing.kind, postProcessing.revision)
    if (fields.every(value => typeof value === 'string')) return leafPolicy('embeddingSpace', fields)
  }
  return requireRustRuntime().coreJsGlue('embeddingFacade', ['embeddingSpace', profile]) as EmbeddingSpaceId
}

function declared(capability: EmbeddingCapability<number>) {
  if (capability.state !== 'supported') return
  const { value } = capability
  return typeof value === 'number' ? value : undefined
}

export function readLimits(model: ResolvedEmbeddingModelInfo,
  overrides: Partial<ResolvedEmbeddingBatchLimits> | undefined,
  estimateTokens: ResolvedEmbeddingBatchLimits['estimateTokens']): ResolvedEmbeddingBatchLimits {
  // With overrides, the core requests only the catalog fields it needs, including observable getters.
  if (overrides != null) {
    return resolveNumericCapabilities('embeddingLimits', model, overrides, 'estimateTokens', estimateTokens)
  }
  const facts = [declared(model.maxBatchItems), declared(model.maxBatchTokens), declared(model.maxBatchBytes)]
  const [maxItems, maxTokens, maxBytes] = leafPolicy<[number, number, number]>('embeddingLimits', facts)
  return { maxItems, maxTokens, maxBytes, estimateTokens }
}
