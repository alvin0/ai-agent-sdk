/**
 * Aggregates per-batch usage evidence into one honest `Logical_Call` report.
 *
 * The vocabulary (`EmbeddingTokenUsage`, `EmbeddingUsageReport`,
 * `EmbeddingUsageStatus`, `validateEmbeddingUsage`,
 * `classifyEmbeddingUsageStatus`) is owned by `embedding/usage.ts`. This file
 * adds only the aggregation: it walks the evidence collected from every
 * `Physical_Batch` that was actually dispatched and folds it into a single
 * report plus warnings.
 *
 * Two rules drive every branch here:
 *
 * 1. Nothing is invented. A batch whose provider reported no readable usage
 *    contributes no tokens, and its absence downgrades the whole call to
 *    `partial` or `missing` rather than being counted as a zero
 *    (Requirements 16.2, 16.3). The absence is also stated out loud: a batch that
 *    reported nothing raises `usage-unreported`, one whose report could not be
 *    read raises `usage-malformed`.
 * 2. Cache and provider input counts are derived from the same evidence, so
 *    `inputsFromCache + inputsFromProvider === inputCount` holds by
 *    construction rather than by a caller remembering to keep them in step
 *    (Requirement 5.4).
 *
 * @module ai-agent-sdk/core/composition/embedding/usage
 */

import type { EmbeddingWarning } from '../../embedding/result.ts'
import type { EmbeddingTokenUsage, EmbeddingUsageReport } from '../../embedding/usage.ts'
import { classifyEmbeddingUsageStatus, validateEmbeddingUsage } from '../../embedding/usage.ts'
import { embeddingCounterFact, embeddingUsageSource } from '../../embedding/usage-facts.ts'
import { getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'

/**
 * What one dispatched `Physical_Batch` left behind.
 *
 * `usage` is deliberately `unknown`: it is raw provider evidence that has not
 * been proven to be a usage shape yet. `validateEmbeddingUsage` is the only
 * thing allowed to decide what it means.
 */
export interface EmbeddingBatchUsageEvidence {
  /** Input indexes this batch carried, in `Logical_Call` numbering. */
  readonly itemIndexes: readonly number[]
  /** `Provider_Attempt`s spent on this batch, retries included (Requirement 16.6). */
  readonly attempts: number
  /** Absent when the provider reported nothing at all. */
  readonly usage?: unknown
}

/** Everything the aggregator needs about one `Logical_Call`. */
export interface EmbeddingUsageAggregationInput {
  /** Inputs of the `Logical_Call`, cache hits included. */
  readonly inputCount: number
  /** Evidence for the batches that were sent to the provider; cache hits have none. */
  readonly batches: readonly EmbeddingBatchUsageEvidence[]
}

/** The report and the warnings that explain it. */
export interface EmbeddingUsageAggregation {
  readonly report: EmbeddingUsageReport
  readonly warnings: readonly EmbeddingWarning[]
}

interface BatchReading {
  /** Present only when the provider reported a readable input bucket. */
  readonly reported?: EmbeddingTokenUsage
  readonly malformed: boolean
}

/**
 * Turns one batch's raw evidence into a readable-or-not decision.
 *
 * `overflow` is treated as unreadable, not as a large number: a count past safe
 * integer precision is authority lost, so it may not enter a published total.
 */
function readBatch(evidence: EmbeddingBatchUsageEvidence): BatchReading {
  if (evidence.usage === undefined) return { malformed: false }
  const validation = validateEmbeddingUsage(evidence.usage)
  const malformed = validation.invalidFields.length > 0 || validation.overflow
  const reported = validation.overflow ? undefined : validation.reported
  return reported === undefined ? { malformed: true } : { reported, malformed }
}

function malformedWarning(itemIndexes: readonly number[]): EmbeddingWarning {
  return Object.freeze<EmbeddingWarning>({
    code: 'usage-malformed',
    ...(itemIndexes.length === 0 ? {} : { itemIndexes: Object.freeze([...itemIndexes]) }),
    message: 'provider reported usage that could not be read as embedding token counts',
  })
}

/**
 * Raised for a batch that was dispatched and came back with no usage at all.
 *
 * This is the absence half of Requirement 16.2, and it belongs here rather than
 * in an adapter: `status: 'missing'`/`'partial'` and the warning that explains it
 * are the same statement about the same evidence, and only the aggregator knows
 * a batch was dispatched. An endpoint that reports nothing by design — Gemini's
 * `batchEmbedContents` — therefore needs no per-provider warning code, and no
 * provider can report a `0` in place of the silence and have it pass unremarked.
 */
function unreportedWarning(itemIndexes: readonly number[]): EmbeddingWarning {
  return Object.freeze<EmbeddingWarning>({
    code: 'usage-unreported',
    ...(itemIndexes.length === 0 ? {} : { itemIndexes: Object.freeze([...itemIndexes]) }),
    message: 'provider reported no usage for this batch; no token count was assumed',
  })
}

/**
 * Counts the distinct inputs the provider actually saw.
 *
 * Indexes outside the `Logical_Call` range are ignored rather than trusted:
 * counting them would let `inputsFromProvider` exceed `inputCount` and break the
 * sum invariant that Requirement 5.4 asks for.
 */
function countProviderInputs(batches: readonly EmbeddingBatchUsageEvidence[], inputCount: number): number {
  const seen = new Set<number>()
  for (const batch of batches) {
    for (const index of batch.itemIndexes) {
      if (Number.isInteger(index) && index >= 0 && index < inputCount) seen.add(index)
    }
  }
  return seen.size
}

function sumBatchUsage(batches: readonly EmbeddingBatchUsageEvidence[], warnings: EmbeddingWarning[]) {
  let batchesWithUsage = 0
  // The sum of every attempt spent on the call, retries included. Zero here can
  // only come from an empty batch list, never from a default (Requirement 16.6).
  let providerAttempts = 0
  let inputTokens = 0
  let totalTokens = 0
  let everyReadableBatchHasTotal = true

  for (const batch of batches) {
    providerAttempts += Number.isSafeInteger(batch.attempts) && batch.attempts > 0 ? batch.attempts : 0
    const reading = readBatch(batch)
    // Absence and unreadability are different facts about the provider, so they
    // carry different codes; neither one contributes a token count.
    if (batch.usage === undefined) warnings.push(unreportedWarning(batch.itemIndexes))
    else if (reading.malformed) warnings.push(malformedWarning(batch.itemIndexes))
    if (reading.reported === undefined) continue
    batchesWithUsage += 1
    inputTokens += reading.reported.inputTokens
    if (reading.reported.totalTokens === undefined) everyReadableBatchHasTotal = false
    else totalTokens += reading.reported.totalTokens
  }

  return { batchesWithUsage, providerAttempts, inputTokens, totalTokens, everyReadableBatchHasTotal }
}

/**
 * Folds batch evidence into one `EmbeddingUsageReport`.
 *
 * `status` follows the coverage of the batches that were dispatched, so a call
 * served entirely from cache reports `missing` with `batches: 0` instead of
 * claiming complete knowledge of a cost that was never incurred. `tokens` is
 * published only for `complete`, and `totalTokens` only when every readable
 * batch reported one — a partial sum of totals would understate the call.
 */
export function aggregateEmbeddingUsage(input: EmbeddingUsageAggregationInput): EmbeddingUsageAggregation {
  const inputCount = captureInputCount(input)
  const batches = input.batches
  const warnings: EmbeddingWarning[] = []

  const { batchesWithUsage, providerAttempts, inputTokens, totalTokens, everyReadableBatchHasTotal }
    = sumBatchUsage(batches, warnings)

  const status = classifyEmbeddingUsageStatus(batches.length, batchesWithUsage)
  const inputsFromProvider = countProviderInputs(batches, inputCount)
  return formatUsage(batches, warnings, {
    inputCount, status, batchesWithUsage, providerAttempts, inputsFromProvider, inputTokens,
    totalTokens: everyReadableBatchHasTotal ? totalTokens : undefined,
  })
}

function captureInputCount(input: EmbeddingUsageAggregationInput): number {
  return Number.isSafeInteger(input.inputCount) && input.inputCount > 0 ? input.inputCount : 0
}

interface UsageSummary {
  readonly inputCount: number
  readonly status: EmbeddingUsageReport['status']
  readonly batchesWithUsage: number
  readonly providerAttempts: number
  readonly inputsFromProvider: number
  readonly inputTokens: number
  readonly totalTokens: number | undefined
}

function formatUsage(batches: readonly EmbeddingBatchUsageEvidence[], warnings: EmbeddingWarning[],
  summary: UsageSummary): EmbeddingUsageAggregation {
  const {
    status, inputTokens, totalTokens, batchesWithUsage, providerAttempts, inputsFromProvider, inputCount,
  } = summary
  const tokens = status === 'complete'
    ? Object.freeze<EmbeddingTokenUsage>(totalTokens === undefined ? { inputTokens } : { inputTokens, totalTokens })
    : undefined

  return Object.freeze({
    report: Object.freeze<EmbeddingUsageReport>({
      status,
      ...(tokens === undefined ? {} : { tokens }),
      batches: batches.length,
      batchesWithUsage,
      providerAttempts,
      // Derived from the same evidence, so the two always sum to `inputCount`.
      inputsFromCache: inputCount - inputsFromProvider,
      inputsFromProvider,
    }),
    warnings: Object.freeze(warnings),
  })
}

type UsageRollup = InstanceType<RustRuntime['EmbeddingUsageRollup']>
const USAGE_ROW_WIDTH = 4
const USAGE_BATCH_LIMIT = 128
const INDEX_BATCH_LIMIT = 1_024
const MISSING_COUNTER = Number.NEGATIVE_INFINITY
const coverage = ['missing', 'partial', 'complete'] as const

/** The run builds the batch evidence and its frozen input indexes. Only provider usage is opaque. */
export function aggregateCapturedEmbeddingUsage(input: EmbeddingUsageAggregationInput): EmbeddingUsageAggregation {
  const runtime = getRustRuntime()
  if (runtime === undefined) return aggregateEmbeddingUsage(input)
  const inputCount = captureInputCount(input)
  const batches = input.batches
  const warnings: EmbeddingWarning[] = []
  const indexCount = oneShotIndexCount(batches)
  const summary = indexCount === undefined
    ? rollupInParts(runtime, batches, inputCount, warnings)
    : rollupInOneCall(runtime, batches, inputCount, { indexCount, warnings })
  const [status, batchesWithUsage, providerAttempts, inputTokens, totalTokens, inputsFromProvider] = summary
  return formatUsage(batches, warnings, {
    status: coverage[status!]!, batchesWithUsage: batchesWithUsage!, providerAttempts: providerAttempts!,
    inputTokens: inputTokens!, totalTokens: Number.isNaN(totalTokens) ? undefined : totalTokens,
    inputCount, inputsFromProvider: inputsFromProvider!,
  })
}

function oneShotIndexCount(batches: readonly EmbeddingBatchUsageEvidence[]): number | undefined {
  if (batches.length > USAGE_BATCH_LIMIT) return undefined
  let count = 0
  for (const batch of batches) {
    count += batch.itemIndexes.length
    if (count > INDEX_BATCH_LIMIT) return undefined
  }
  return count
}

function rollupInOneCall(runtime: RustRuntime, batches: readonly EmbeddingBatchUsageEvidence[], inputCount: number,
  output: { readonly indexCount: number; readonly warnings: EmbeddingWarning[] }): Float64Array {
  const rowWords = batches.length * USAGE_ROW_WIDTH
  const words = new Float64Array(rowWords + output.indexCount)
  for (let index = 0; index < batches.length; index++) {
    captureUsageRow(words, index * USAGE_ROW_WIDTH, batches[index]!)
  }
  let offset = rowWords
  for (const batch of batches) {
    for (const index of batch.itemIndexes) words[offset++] = typeof index === 'number' ? index : Number.NaN
  }
  const result = runtime.embeddingUsageRollupOnce(inputCount, batches.length, words)
  appendUsageWarnings(batches, 0, result.subarray(6), output.warnings)
  return result
}

function rollupInParts(runtime: RustRuntime, batches: readonly EmbeddingBatchUsageEvidence[], inputCount: number,
  warnings: EmbeddingWarning[]): Float64Array {
  const rollup = new runtime.EmbeddingUsageRollup(inputCount)
  try {
    offerCapturedUsage(rollup, batches, warnings)
    offerCapturedIndexes(rollup, batches, inputCount)
    return rollup.finish(batches.length)
  } finally {
    rollup.free?.()
  }
}

function packCounter(value: number | undefined): number {
  if (value === undefined) return MISSING_COUNTER
  return value === MISSING_COUNTER ? Number.NaN : value
}

function captureUsageRow(rows: Float64Array, offset: number, batch: EmbeddingBatchUsageEvidence): void {
  rows[offset] = batch.attempts
  const usage = batch.usage
  rows[offset + 3] = Number(usage !== undefined)
  if (usage === undefined) {
    rows[offset + 1] = MISSING_COUNTER
    rows[offset + 2] = MISSING_COUNTER
    return
  }
  const source = embeddingUsageSource(usage)
  rows[offset + 1] = packCounter(embeddingCounterFact(source, 'inputTokens'))
  rows[offset + 2] = packCounter(embeddingCounterFact(source, 'totalTokens'))
}

function offerCapturedUsage(rollup: UsageRollup, batches: readonly EmbeddingBatchUsageEvidence[],
  warnings: EmbeddingWarning[]): void {
  const rows = new Float64Array(Math.min(batches.length, USAGE_BATCH_LIMIT) * USAGE_ROW_WIDTH)
  for (let start = 0; start < batches.length; start += USAGE_BATCH_LIMIT) {
    const length = Math.min(batches.length - start, USAGE_BATCH_LIMIT)
    for (let offset = 0; offset < length; offset++) {
      captureUsageRow(rows, offset * USAGE_ROW_WIDTH, batches[start + offset]!)
    }
    const words = length * USAGE_ROW_WIDTH
    const decisions = rollup.offer(words === rows.length ? rows : rows.subarray(0, words))
    appendUsageWarnings(batches, start, decisions, warnings)
  }
}

function appendUsageWarnings(batches: readonly EmbeddingBatchUsageEvidence[], start: number,
  decisions: Uint8Array | Float64Array, warnings: EmbeddingWarning[]): void {
  for (let offset = 0; offset < decisions.length; offset++) {
    const decision = decisions[offset]
    if (decision === 1) warnings.push(unreportedWarning(batches[start + offset]!.itemIndexes))
    else if (decision === 2) warnings.push(malformedWarning(batches[start + offset]!.itemIndexes))
  }
}

function offerCapturedIndexes(rollup: UsageRollup, batches: readonly EmbeddingBatchUsageEvidence[],
  inputCount: number): void {
  if (batches.length === 0 || inputCount === 0) return
  const indexes = new Float64Array(Math.min(inputCount, INDEX_BATCH_LIMIT))
  let size = 0
  for (const batch of batches) {
    for (const index of batch.itemIndexes) {
      indexes[size++] = typeof index === 'number' ? index : Number.NaN
      if (size === indexes.length) {
        rollup.addIndexes(indexes)
        size = 0
      }
    }
  }
  if (size > 0) rollup.addIndexes(indexes.subarray(0, size))
}
