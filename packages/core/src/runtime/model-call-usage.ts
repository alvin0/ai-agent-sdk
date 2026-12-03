import type { StreamChunk } from '../stream/chunk.ts'
import type { OperationStatus, SafeErrorRecord } from '../observation/event.ts'
import { OBSERVATION_ERROR_CODES, type EndProviderAttemptInput } from '../observation/report.ts'
import { classifyUsageCoverage, possiblyBilledAttemptsWithoutUsage, validateUsageCounters,
  type AttemptUsageReport, type UsageCounters, type UsageCoverage } from '../observation/usage.ts'
import { getRustRuntime } from '../internal/rust-runtime/index.ts'
import { coverageByCode } from '../observation/usage-coverage-policy.ts'
import {
  COUNTER_KEYS, MISSING_COUNTER, decodeUsageValidation, validatedRows,
} from '../observation/usage-counter-runtime.ts'

type ValidatedUsage = ReturnType<typeof validateUsageCounters>

/** Overlapping evidence establishes per-counter lower bounds without identifying an attempt. */
export function mergeUsageLowerBounds(attempts: UsageCounters, call: UsageCounters):
ValidatedUsage & { readonly supplemented: boolean } {
  const runtime = getRustRuntime()
  if (runtime !== undefined && canMergeCounterRows(attempts, call)) {
    const rows = new Float64Array(COUNTER_KEYS.length * 2)
    for (const [index, key] of COUNTER_KEYS.entries()) {
      rows[index] = attempts[key] ?? MISSING_COUNTER
      rows[index + COUNTER_KEYS.length] = call[key] ?? MISSING_COUNTER
    }
    const result = runtime.mergeUsageCounterRows(rows)
    return { ...decodeUsageValidation(result), supplemented: result[9] === 1 }
  }
  const counters = { ...attempts }
  for (const key of Object.keys(call) as (keyof UsageCounters)[]) {
    counters[key] = Math.max(attempts[key] ?? 0, call[key]!)
  }
  // Combining different subsets cannot establish a new exact total.
  const validated = validateUsageCounters(counters)
  const supplemented = validated.invalidFields.length > 0
    || (Object.keys(counters) as (keyof UsageCounters)[]).some(key => counters[key] !== attempts[key])
  return { ...validated, supplemented }
}

function canMergeCounterRows(attempts: UsageCounters, call: UsageCounters): boolean {
  return COUNTER_KEYS.every(key => !Object.hasOwn(Object.prototype, key))
    && [attempts, call].every(row => validatedRows.has(row) || Reflect.ownKeys(row).length === 0)
}

export function attemptCoverage(input: EndProviderAttemptInput, validated: ValidatedUsage): UsageCoverage {
  const notSent = input.dispatchState === 'not-sent'
  const complete = !notSent && validated.complete && input.usageFinal !== false
  const counters = !notSent && !complete && Object.keys(validated.reported).length > 0
  const runtime = getRustRuntime()
  if (runtime !== undefined) {
    return coverageByCode[runtime.terminalAttemptCoverage(notSent, complete, counters)] ?? 'missing'
  }
  if (notSent) return 'not-applicable'
  if (complete) return 'complete'
  return counters ? 'partial' : 'missing'
}

export function supplementedCoverage(
  previous: UsageCoverage, invalid: boolean, reported: UsageCounters,
): UsageCoverage {
  const counters = !invalid && previous === 'missing' && Object.keys(reported).length > 0
  const runtime = getRustRuntime()
  if (runtime !== undefined) {
    const code = runtime.supplementedAttemptCoverage(coverageByCode.indexOf(previous), invalid, counters)
    return coverageByCode[code] ?? previous
  }
  return invalid || counters ? 'partial' : previous
}

export function invalidAttemptUsage(validated: ValidatedUsage): SafeErrorRecord | undefined {
  if (validated.invalidFields.length > 0 || validated.overflow) return usageValidationError(validated, 'attempt')
  return undefined
}

export function usageValidationError(validated: ValidatedUsage, owner: 'call' | 'attempt'): SafeErrorRecord {
  const overflowMessage = owner === 'attempt'
    ? 'provider attempt usage counters overflowed safe integer validation'
    : 'provider usage counters overflowed safe integer aggregation'
  const invalidMessage = owner === 'attempt' ? 'provider attempt usage' : 'provider usage'
  return Object.freeze({
    type: 'UsageValidationError',
    message: validated.overflow
      ? overflowMessage
      : `${invalidMessage} contained invalid fields: ${validated.invalidFields.join(', ')}`,
    code: validated.overflow ? OBSERVATION_ERROR_CODES.USAGE_COUNTER_OVERFLOW : OBSERVATION_ERROR_CODES.USAGE_INVALID,
  })
}

export function modelCallCoverage(
  attempts: readonly AttemptUsageReport[], declared: boolean,
  validated: ValidatedUsage | undefined, preDispatch: boolean,
): UsageCoverage {
  if (attempts.length > 0 || declared) return classifyUsageCoverage(attempts)
  if (validated === undefined) return preDispatch ? 'not-applicable' : 'missing'
  return validated.complete ? 'complete' : 'partial'
}

export function billedAttemptsWithoutUsage(attempts: readonly AttemptUsageReport[], coverage: UsageCoverage): number {
  if (attempts.length > 0) return possiblyBilledAttemptsWithoutUsage(attempts)
  return coverage === 'missing' || coverage === 'partial' ? 1 : 0
}

export function finishStatus(chunk: Extract<StreamChunk, { type: 'finish' }>): OperationStatus {
  if (chunk.reason.kind === 'aborted') return 'aborted'
  return chunk.reason.kind === 'error' ? 'error' : 'success'
}
