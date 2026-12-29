import { leafPolicy } from '../internal/rust-host/leaf.ts'
import type { EmbeddingAdapter, PrepareEmbeddingOptions, PreparedEmbeddingCall } from './adapter.ts'
import { estimateTokens } from './limits.ts'

type Arguments = Parameters<EmbeddingAdapter['prepareEmbeddingCall']>
type Fixed = Pick<PreparedEmbeddingCall, 'profile' | 'spaceId' | 'limits'>
type Methods = Pick<EmbeddingAdapter, 'prepareEmbeddingCall' | 'resolveEmbeddingModel' | 'embeddingProfile'>

interface Slot { methods: Methods; resolved?: Fixed; exposed?: boolean }
const slots = new WeakMap<PrepareEmbeddingOptions, Slot>()

export function bindPreparation(adapter: Pick<EmbeddingAdapter, 'prepareEmbeddingCall'>, methods: Methods) {
  let slot: Slot | undefined = { methods }
  return (...args: Arguments) => {
    const invoke = adapter.prepareEmbeddingCall
    if (invoke !== methods.prepareEmbeddingCall) slot = undefined
    if (slot) slots.set(args[2], slot)
    return Reflect.apply(invoke, adapter, args) as Promise<PreparedEmbeddingCall>
  }
}

function projected(args: Arguments): Fixed {
  const [provider, model, { dimensions, limits }] = args
  const { maxItems, maxTokens, maxBytes } = limits ?? {}
  const number = (value: unknown) => typeof value === 'number' ? value : null
  const value = leafPolicy<Fixed>('embeddingUnlisted', {
    provider, id: model, dimensions: number(dimensions), maxItems: number(maxItems), maxTokens: number(maxTokens),
    maxBytes: number(maxBytes),
  })
  return { ...value, limits: { ...value.limits, estimateTokens: limits?.estimateTokens ?? estimateTokens } }
}

// Only untouched SDK methods and the detached settings of a single handle can use this projection.
// Each call still awaits model resolution, observes both methods and owns a fresh profile and limits.
export function fixedProjection(args: Arguments, resolve: EmbeddingAdapter['resolveEmbeddingModel'],
  profile: EmbeddingAdapter['embeddingProfile']): Fixed | undefined {
  const slot = slots.get(args[2])
  if (!slot || slot.exposed) return
  if (resolve !== slot.methods.resolveEmbeddingModel || profile !== slot.methods.embeddingProfile) {
    slot.exposed = true
    return
  }
  const fixed = slot.resolved ??= projected(args)
  return { profile: { ...fixed.profile }, spaceId: fixed.spaceId, limits: { ...fixed.limits } }
}
