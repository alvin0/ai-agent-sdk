import type { EmbeddingCacheEntry, EmbeddingCacheOptions } from '../../embedding/handle.ts'
import type { EmbeddingProfile, EmbeddingSpaceId } from '../../embedding/profile.ts'
import { requireEmbeddingRuntime, sameEmbeddingSpace } from '../../embedding/rust.ts'
import { scan } from '../../embedding/vector-facts.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { EmbeddingCacheKeyInput } from './cache.ts'

export async function cacheKey(input: EmbeddingCacheKeyInput): Promise<string> {
  const { profile, purpose, scope, contentParts } = input
  let post: EmbeddingProfile['postProcessing']
  return compositionPolicy('embeddingCacheKeyFields', purpose, (op, field) => {
    switch (op) {
      case 'recipe': return profile[field as 'documentRecipeRevision' | 'queryRecipeRevision']
      case 'post': post = profile.postProcessing; return null
      case 'prefix': return [scope, profile.modelIdentity, profile.modelRevision, profile.profileRevision,
        String(profile.dimensions), post?.kind, post?.revision]
      default: return Array.from(contentParts, part => [part.type, part.text]).flat()
    }
  })
}

export async function cacheRead(cache: EmbeddingCacheOptions, key: string, space: EmbeddingSpaceId, dimensions?: number)
  : Promise<EmbeddingCacheEntry | undefined> {
  try {
    const entry = await cache.store.get(key)
    if (!entry || typeof entry !== 'object') return
    const stored = entry.space
    if (typeof stored !== 'string' || !sameEmbeddingSpace(stored, space)) return
    const values = entry.values
    if (!Array.isArray(values)) return
    const width = values.length
    if (!requireEmbeddingRuntime().embeddingCacheExtent(width, dimensions)) return
    const copy: number[] = []
    const invalid = scan(values, copy)
    const accepted = compositionPolicy<boolean>('embeddingCacheCandidate', { width, dimensions, invalid })
    if (accepted) return Object.freeze({ space, values: Object.freeze(copy) })
  } catch {
    // A broken store or an unreadable entry supplies no usable vector.
  }
  return undefined
}

export async function cacheWrite(cache: EmbeddingCacheOptions, key: string, entry: EmbeddingCacheEntry): Promise<void> {
  try {
    await cache.store.set(key, Object.freeze({ space: entry.space, values: Object.freeze([...entry.values]) }))
  } catch {
    // Publication of a valid provider result does not depend on this write.
  }
}
