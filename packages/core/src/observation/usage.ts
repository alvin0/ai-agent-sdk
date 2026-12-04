import { utf16StringFromWords } from '../primitives/utf16.ts'
import type { SpanId } from './context.ts'
import type { OperationStatus, SafeErrorRecord } from './event.ts'
import { getRustRuntime, type RustRuntime } from '../internal/rust-runtime/index.ts'
import { MISSING_COUNTER, decodeCounters, decodeUsageValidation, validatedRows } from './usage-counter-runtime.ts'
import { CoverageFact, decideUsageCoverage } from './usage-coverage-policy.ts'

export type UsageCoverage = 'complete' | 'partial' | 'estimated' | 'missing' | 'not-applicable'
export type DispatchState = 'not-sent' | 'sent' | 'unknown'

export interface UsageCounters {
  readonly inputTokens?: number
  readonly outputTokens?: number
  readonly totalTokens?: number
  readonly cacheReadTokens?: number
  readonly cacheWriteTokens?: number
  readonly reasoningTokens?: number
}

export interface AttemptUsageReport {
  readonly attemptId: string
  readonly spanId: SpanId
  readonly attemptNumber: number
  readonly status: OperationStatus
  readonly startedAt: string
  readonly endedAt: string
  readonly durationMs: number
  /**
   * Milliseconds from this attempt's start until its first output chunk (text,
   * reasoning, image or tool-call delta, or a completed block) reached the caller.
   * Omitted when the attempt produced no output. `durationMs - firstOutputMs` is
   * the streaming window, so `reported.outputTokens` over it approximates output
   * throughput.
   */
  readonly firstOutputMs?: number
  readonly dispatchState: DispatchState
  readonly coverage: UsageCoverage
  readonly reported: UsageCounters
  readonly estimated?: UsageCounters
  /** Scheme, host and explicit non-default port retained without path/query. */
  readonly origin?: string
  readonly httpStatus?: number
  readonly providerRequestId?: string
  readonly error?: SafeErrorRecord
}

const COUNTER_KEYS = ['inputTokens', 'outputTokens', 'totalTokens', 'cacheReadTokens', 'cacheWriteTokens',
  'reasoningTokens'] as const
type CounterKey = typeof COUNTER_KEYS[number]

export interface UsageValidationResult {
  readonly reported: UsageCounters
  readonly invalidFields: readonly CounterKey[]
  readonly complete: boolean
  readonly overflow: boolean
}

function validCounter(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}

const UNREADABLE_COUNTER = Symbol('unreadable usage counter')

function readCounter(source: Readonly<Record<string, unknown>>, key: CounterKey): unknown {
  try {
    return Reflect.get(source, key)
  } catch {
    return UNREADABLE_COUNTER
  }
}

type MutableCounters = Partial<Record<CounterKey, number>>

function collectCounters(source: Readonly<Record<string, unknown>>, counters: MutableCounters,
  invalid: CounterKey[]): void {
  for (const key of COUNTER_KEYS) {
    const field = readCounter(source, key)
    if (field === undefined) continue
    if (validCounter(field)) counters[key] = field
    else invalid.push(key)
  }
}

function sumDisjointCounters(counters: MutableCounters): { disjoint: number; overflow: boolean } {
  let disjoint = 0
  let overflow = false
  for (const key of ['inputTokens', 'cacheReadTokens', 'cacheWriteTokens', 'outputTokens'] as const) {
    const next = disjoint + (counters[key] ?? 0)
    if (!Number.isSafeInteger(next)) {
      overflow = true
      disjoint = Number.MAX_SAFE_INTEGER
    } else disjoint = next
  }
  return { disjoint, overflow }
}

function validateCounterRelationships(counters: MutableCounters, invalid: CounterKey[],
  sum: { disjoint: number; overflow: boolean }): void {
  const { disjoint, overflow } = sum
  if (!overflow && counters.totalTokens !== undefined && counters.totalTokens < disjoint) {
    delete counters.totalTokens
    invalid.push('totalTokens')
  }
  if (counters.reasoningTokens !== undefined && counters.outputTokens !== undefined
    && counters.reasoningTokens > counters.outputTokens) {
    delete counters.reasoningTokens
    invalid.push('reasoningTokens')
  }
}

function normalizeTotal(counters: MutableCounters, invalid: CounterKey[],
  options: { normalizedProviderReport: boolean; completeBuckets: boolean; overflow: boolean; disjoint: number }): void {
  const { normalizedProviderReport, completeBuckets, overflow, disjoint } = options
  if (normalizedProviderReport && completeBuckets && counters.totalTokens === undefined && !overflow
    && invalid.length === 0) {
    counters.totalTokens = disjoint
  }
}

/** Rejects invalid fields individually and derives a total only from valid disjoint buckets. */
export function validateUsageCounters(value: unknown, normalizedProviderReport = false): UsageValidationResult {
  const source = counterSource(value)
  const runtime = getRustRuntime()
  if (runtime !== undefined) return validateWithRust(runtime, source, normalizedProviderReport)
  const counters: Partial<Record<CounterKey, number>> = {}
  const invalid: CounterKey[] = []
  collectCounters(source, counters, invalid)
  const sum = sumDisjointCounters(counters)
  const { disjoint, overflow } = sum
  validateCounterRelationships(counters, invalid, sum)
  const completeBuckets = counters.inputTokens !== undefined && counters.outputTokens !== undefined
  normalizeTotal(counters, invalid, { normalizedProviderReport, completeBuckets, overflow, disjoint })
  return Object.freeze({
    reported: Object.freeze({ ...counters }),
    invalidFields: Object.freeze([...new Set(invalid)]),
    complete: completeBuckets && invalid.length === 0 && !overflow,
    overflow,
  })
}

// The host owns property access, including getter failures and field order.
// Negative infinity marks an absent field. NaN marks a nonnumeric or unreadable field.

function counterSource(value: unknown): Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null ? value as Readonly<Record<string, unknown>> : {}
}

function encodeCounter(source: Readonly<Record<string, unknown>>, key: CounterKey): number {
  const value = readCounter(source, key)
  if (value === undefined) return MISSING_COUNTER
  return typeof value === 'number' && value !== MISSING_COUNTER ? value : Number.NaN
}

function validateWithRust(runtime: RustRuntime, source: Readonly<Record<string, unknown>>,
  normalizedProviderReport: boolean): UsageValidationResult {
  const row = Float64Array.from(COUNTER_KEYS, key => encodeCounter(source, key))
  return decodeUsageValidation(runtime.validateUsageCounters(row, Boolean(normalizedProviderReport)))
}

export interface UsageAdditionResult {
  readonly counters: UsageCounters
  readonly overflow: boolean
}

function addValidatedCounters(output: MutableCounters, reported: UsageCounters): boolean {
  let overflow = false
  for (const key of COUNTER_KEYS) {
    const addend = reported[key]
    if (addend === undefined) continue
    const sum = (output[key] ?? 0) + addend
    if (!Number.isSafeInteger(sum) || sum > Number.MAX_SAFE_INTEGER) {
      output[key] = Number.MAX_SAFE_INTEGER
      overflow = true
    } else output[key] = sum
  }
  return overflow
}

export function addUsageCounters(values: readonly UsageCounters[]): UsageAdditionResult {
  const runtime = getRustRuntime()
  if (runtime !== undefined) return addWithRust(runtime, values)
  const output: Partial<Record<CounterKey, number>> = {}
  let overflow = false
  let comparableTotal = true
  for (const value of values) {
    const validated = validateUsageCounters(value)
    if (validated.invalidFields.length > 0) {
      throw new TypeError('usage counters must be validated before aggregation')
    }
    // Individually valid buckets remain known even when their disjoint total
    // exceeds safe integer precision. Keep them and report loss of authority.
    overflow ||= validated.overflow
    if (hasUsageCounters(validated.reported) && validated.reported.totalTokens === undefined) {
      comparableTotal = false
    }
    const additionOverflow = addValidatedCounters(output, validated.reported)
    overflow ||= additionOverflow
  }
  // A subset's total cannot describe buckets summed over a wider scope.
  // Leaf reports retain the original evidence; do not invent missing buckets.
  if (!comparableTotal) delete output.totalTokens
  const validated = validateUsageCounters(output)
  overflow ||= validated.overflow
  return Object.freeze({ counters: validated.reported, overflow })
}

function addWithRust(runtime: RustRuntime, values: readonly UsageCounters[]): UsageAdditionResult {
  const rows: number[] = []
  const row = new Float64Array(COUNTER_KEYS.length)
  for (const value of values) {
    const source = counterSource(value)
    const validated = canBatchValidatedRow(source)
    for (const [index, key] of COUNTER_KEYS.entries()) {
      const counter = encodeCounter(source, key)
      row[index] = counter
      rows.push(counter)
    }
    if (!validated) assertValidRow(runtime, row)
  }
  const totals = sumRustUsageRows(runtime, Float64Array.from(rows))
  return Object.freeze({ counters: decodeCounters(totals), overflow: totals.at(6) === 1 })
}

function sumRustUsageRows(runtime: RustRuntime, rows: Float64Array): Float64Array {
  const minCounters = 8 * COUNTER_KEYS.length
  const maxCounters = 262_144
  if (runtime.addUsageCounterSetsPacked === undefined || rows.length < minCounters || rows.length > maxCounters) {
    return runtime.addUsageCounterSets(rows)
  }
  // Native copies the immutable code units in bulk. The view preserves each Float64 bit pattern.
  const words = new Uint16Array(rows.buffer, rows.byteOffset, rows.byteLength / Uint16Array.BYTES_PER_ELEMENT)
  return runtime.addUsageCounterSetsPacked(utf16StringFromWords(words))
}

function canBatchValidatedRow(source: Readonly<Record<string, unknown>>): boolean {
  // SDK-produced rows are frozen data objects. Inherited counter properties can
  // still affect absent fields and must go through the fail-fast path.
  return validatedRows.has(source) && COUNTER_KEYS.every(key => !Object.hasOwn(Object.prototype, key))
}

function assertValidRow(runtime: RustRuntime, row: Float64Array): void {
  const validated = runtime.validateUsageCounters(row, false)
  if (validated.at(6) !== 0 || validated.at(7) !== 0) {
    throw new TypeError('usage counters must be validated before aggregation')
  }
}

export function hasUsageCounters(value: UsageCounters | undefined): boolean {
  return value !== undefined && COUNTER_KEYS.some(key => value[key] !== undefined)
}

export function classifyUsageCoverage(
  attempts: readonly Pick<AttemptUsageReport, 'dispatchState' | 'coverage' | 'reported'>[],
  estimated?: UsageCounters,
): UsageCoverage {
  if (attempts.length === 0 || attempts.every(attempt => attempt.dispatchState === 'not-sent')) {
    return decideUsageCoverage(0)
  }
  const dispatched = attempts.filter(attempt => attempt.dispatchState !== 'not-sent')
  if (dispatched.length > 0 && dispatched.every(attempt => attempt.coverage === 'complete')) {
    return decideUsageCoverage(CoverageFact.dispatched | CoverageFact.allComplete)
  }
  if (dispatched.some(attempt => hasUsageCounters(attempt.reported))) {
    return decideUsageCoverage(CoverageFact.dispatched | CoverageFact.reported)
  }
  return decideUsageCoverage(CoverageFact.dispatched | (hasUsageCounters(estimated) ? CoverageFact.estimated : 0))
}

export function possiblyBilledAttemptsWithoutUsage(
  attempts: readonly Pick<AttemptUsageReport, 'dispatchState' | 'reported'>[],
): number {
  return attempts.filter(attempt => attempt.dispatchState !== 'not-sent' && !hasUsageCounters(attempt.reported)).length
}
