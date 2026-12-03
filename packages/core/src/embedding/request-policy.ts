import { getRustRuntime, type RustRuntime } from '../internal/rust-runtime/index.ts'
import type { PreparedEmbeddingCall } from './adapter.ts'
import type { EmbeddingCapability, ResolvedEmbeddingModelInfo } from './catalog.ts'
import type { EmbeddingItem, EmbeddingTruncation } from './request.ts'

export const CapabilityDecision = {
  accept: 0, malformedDimension: 1, unsupportedDimension: 2, unsupportedTruncation: 3,
} as const

const Fact = { widthDeclared: 0, widthAccepted: 1, allowsTruncation: 2, truncationUnsupported: 3 } as const

type ModelWidth = Extract<ResolvedEmbeddingModelInfo['dimensions'], { readonly state: 'supported' }>
interface CapabilityRequest {
  readonly truncation: EmbeddingTruncation
  readonly truncationSupport?: EmbeddingCapability<boolean>
}

function readCapabilities(request: CapabilityRequest, prepared: PreparedEmbeddingCall, width: number | undefined) {
  let declared: ModelWidth | undefined
  return (fact: number): boolean => {
    switch (fact) {
      case Fact.widthDeclared: {
        const capability = prepared.model.dimensions
        if (capability.state !== 'supported') return false
        declared = capability
        return true
      }
      case Fact.widthAccepted: return !!declared!.value.includes(width!)
      case Fact.allowsTruncation: return request.truncation === 'allow'
      case Fact.truncationUnsupported: return request.truncationSupport?.state === 'unsupported'
      default: throw new Error(`Unknown embedding request fact: ${fact}`)
    }
  }
}

export function embeddingCapabilityDecision(
  request: CapabilityRequest, prepared: PreparedEmbeddingCall, width: number | undefined,
): number {
  const rust = getRustRuntime()
  const read = readCapabilities(request, prepared, width)
  if (rust !== undefined) {
    const numeric = width === undefined || typeof width === 'number' ? width : Number.NaN
    return rust.embeddingRequestCapabilities(numeric, read)
  }
  return compatibilityCapabilities(width, read)
}

function compatibilityCapabilities(width: number | undefined, read: (fact: number) => boolean): number {
  if (width !== undefined) {
    if (!Number.isInteger(width) || width <= 0) return CapabilityDecision.malformedDimension
    if (read(Fact.widthDeclared) && !read(Fact.widthAccepted)) return CapabilityDecision.unsupportedDimension
  }
  return read(Fact.allowsTruncation) && read(Fact.truncationUnsupported)
    ? CapabilityDecision.unsupportedTruncation : CapabilityDecision.accept
}

// The runtime owns these plain item arrays. Public callers can supply getters and iterators whose
// index reads must stay interleaved with estimator calls.
const capturedItems = new WeakSet<readonly EmbeddingItem[]>()

export function trackCapturedEmbeddingItems(items: readonly EmbeddingItem[]): readonly EmbeddingItem[] {
  capturedItems.add(items)
  return items
}

export function embeddingTokenLimitApplies(limit: number): boolean {
  if (typeof limit !== 'number') return false
  const rust = getRustRuntime()
  return rust === undefined ? Number.isFinite(limit) && limit > 0 : rust.embeddingTokenLimit(limit)
}

type Estimator = (item: EmbeddingItem) => number

export function oversizedEmbeddingItems(items: readonly EmbeddingItem[], limit: number, estimate: Estimator): number[] {
  const rust = getRustRuntime()
  if (rust !== undefined && capturedItems.has(items)) return batchedEstimates(rust, items, limit, estimate)
  const oversized: number[] = []
  for (const item of items) {
    if (estimate(item) > limit) oversized.push(item.index)
  }
  return oversized
}

const TOKEN_BATCH_SIZE = 1_024

function batchedEstimates(
  rust: RustRuntime, items: readonly EmbeddingItem[], limit: number, estimate: Estimator,
): number[] {
  const oversized: number[] = []
  const batch = new Float64Array(Math.min(items.length, TOKEN_BATCH_SIZE))
  for (let start = 0; start < items.length; start += TOKEN_BATCH_SIZE) {
    const count = Math.min(items.length - start, TOKEN_BATCH_SIZE)
    for (let offset = 0; offset < count; offset++) {
      const value = estimate(items[start + offset]!)
      // Untyped callbacks can still invoke JavaScript coercion, in input order, before the next estimate.
      batch[offset] = typeof value === 'number' ? value : coerceEstimate(value, limit)
    }
    for (const position of rust.embeddingTokenViolations(batch.subarray(0, count), limit)) {
      oversized.push(items[start + position]!.index)
    }
  }
  return oversized
}

function coerceEstimate(value: number, limit: number): number {
  return value > limit ? Infinity : Number.NaN
}
