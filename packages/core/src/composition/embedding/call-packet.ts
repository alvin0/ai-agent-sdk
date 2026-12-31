import { words } from '../../embedding/vector-facts.ts'
export { words } from '../../embedding/vector-facts.ts'
import type { ResolvedRetryPolicy } from '../../contract/retry-policy.ts'
import type { PreparedEmbeddingCall } from '../../embedding/adapter.ts'
import type { EmbeddingErrorOptions } from '../../embedding/errors.ts'
import type { EmbeddingCacheOptions } from '../../embedding/handle.ts'
import { estimateTokens } from '../../embedding/limits.ts'
import type { EmbeddingProfile, EmbeddingSpaceId } from '../../embedding/profile.ts'
import type { EmbeddingPurpose } from '../../embedding/purpose.ts'
import type { EmbeddingItem, EmbeddingTruncation } from '../../embedding/request.ts'
import type { EmbeddingWarning } from '../../embedding/result.ts'
import { requireEmbeddingRuntime } from '../../embedding/rust.ts'
import type { EmbeddingUsageReport } from '../../embedding/usage.ts'
import type { EmbeddingCallObservation } from './observation.ts'
import { encoder, scratch } from './planner-host.ts'

export interface Defaults {
  provider: string
  model: string
  truncation: EmbeddingTruncation
  concurrency: number
  cache?: EmbeddingCacheOptions
  identity?: string
}

export interface Call {
  fixed: Defaults
  dimensions: number | undefined
  retry: ResolvedRetryPolicy | undefined
  purpose: EmbeddingPurpose
  expected: EmbeddingSpaceId | undefined
  signal: AbortSignal
  items: readonly EmbeddingItem[]
  prepared: PreparedEmbeddingCall
  observation: EmbeddingCallObservation
  evidence: { cacheHits: number; providerAttempts: number; spaceId?: EmbeddingSpaceId }
}

export interface Fault {
  kind: 'configuration' | 'provider' | 'request' | 'batch' | 'wait' | 'aborted'
  message: string
  code: string
  options: EmbeddingErrorOptions
}

export interface Send {
  more: boolean
  id: number
  attempt: number
  bytes: number
  tokens: number | string
  indexes: number[]
}

export interface Finish {
  runs: [number | null, number, number][]
  warnings: (number | EmbeddingWarning)[]
  usage: EmbeddingUsageReport
}

interface Measure {
  indexes: number[]
  credit: [number, number, number]
  empty: boolean
}

export type Effect =
  | { lengths: true }
  | { measure: Measure }
  | { read: string[] }
  | { send: Send }
  | { pending: true }
  | { collect: true }
  | { write: number }
  | { wait: { id: number; delay: number; next: number } }
  | { draw: number }
  | { end: number; error: Fault | null }
  | { fault: Fault }
  | { finish: Finish }

export function retryFields(policy: ResolvedRetryPolicy | undefined) {
  if (!policy) return
  const { initialDelayMs, maxDelayMs, jitterRatio } = policy
  const backoff = { initialDelayMs, maxDelayMs, jitterRatio }
  if (policy.mode !== 'normal') return backoff
  const { maxRetries, retryableCodes } = policy
  // JSON turns Infinity into null. Preserve the reported value separately.
  return { ...backoff, maxRetries, infinite: maxRetries === Infinity, retryableCodes: [...retryableCodes] }
}

function cacheFields(profile: EmbeddingProfile) {
  const { modelIdentity, modelRevision, dimensions, documentRecipeRevision,
    queryRecipeRevision, profileRevision, postProcessing: post } = profile
  return { modelIdentity, modelRevision, dimensions, documentRecipeRevision,
    queryRecipeRevision, profileRevision, postProcessing: post && [post.kind, post.revision] }
}

function numeric(value: unknown) { return typeof value === 'number' ? value : null }

function packet(call: Call, custom: boolean) {
  const { fixed, purpose, dimensions, retry, expected, items, prepared } = call
  const { provider, model, identity: group, truncation, concurrency, cache } = fixed
  const widths = dimensions === undefined ? undefined : prepared.model.dimensions
  const limit = prepared.model.maxInputTokens
  const { maxItems, maxTokens, maxBytes } = prepared.limits
  return JSON.stringify({
    provider, model, purpose: typeof purpose === 'string' ? purpose : null, truncation, concurrency,
    dimensions: numeric(dimensions), widthSupplied: dimensions !== undefined,
    expected, space: prepared.spaceId, group, identity: group === undefined ? undefined
      : prepared.profile.compatibilityIdentity,
    supported: widths?.state === 'supported' ? [...widths.value] : undefined,
    tokenLimit: limit.state === 'supported' ? limit.value : undefined,
    bounds: [maxItems, maxTokens, maxBytes], custom, retry: retryFields(retry),
    scope: cache?.scope, profile: cache && cacheFields(prepared.profile),
    parts: cache && items.map(item => item.contentParts.map(part => part.text)),
  })
}

function text(item: EmbeddingItem): string {
  let value = ''
  for (const part of item.contentParts) value += part.text
  return value
}

function bytes(item: EmbeddingItem): number {
  const value = text(item)
  return value.length * 3 <= scratch.length ? encoder.encodeInto(value, scratch).written : encoder.encode(value).length
}

export class Channel {
  readonly flow = new (requireEmbeddingRuntime().EmbeddingFlow)()
  readonly packed = this.flow.packed?.() === true
  readonly sizes: Uint32Array
  private readonly estimate: (value: string) => number

  constructor(readonly call: Call) {
    this.sizes = Uint32Array.from(call.items, bytes)
    this.estimate = call.prepared.limits.estimateTokens
  }

  receive(frame: string): Effect {
    const { effect, hits, attempts } = JSON.parse(frame) as { effect: Effect; hits: number; attempts: number }
    this.call.evidence.cacheHits = hits
    this.call.evidence.providerAttempts = attempts
    return effect
  }

  start() {
    const { call, flow, packed } = this
    const effect = this.receive(flow.start(packet(call, this.estimate !== estimateTokens), words(packed, this.sizes)))
    if (!('fault' in effect && effect.fault.kind === 'configuration')) call.evidence.spaceId = call.prepared.spaceId
    if (!('lengths' in effect)) return effect
    const estimates = Float64Array.from(call.items, item => this.estimate.call(call.prepared.limits, text(item)))
    return this.receive(flow.lengths(words(packed, estimates)))
  }

  measure({ indexes, credit, empty }: Measure): Effect {
    // Only read the prefix requested by Rust, including the planner's one-item lookahead.
    const { estimate, sizes, call } = this
    const rows = new Float64Array(indexes.length)
    let count = 0
    let tokens = 0
    let bytes = 0
    for (const index of indexes) {
      const value = estimate(text(call.items[index]!))
      rows[count++] = value
      tokens += value
      bytes += sizes[index]!
      if ((!empty || count > 1) && (tokens > credit[1] || bytes > credit[2])) break
    }
    return this.receive(this.flow.measured(words(this.packed, rows.subarray(0, count))))
  }
}
