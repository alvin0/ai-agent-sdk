import type { TurnBounds } from '../types.ts'
import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

const LIMIT_FACTS = [
  'maxTotalTokens', 'finalReportReserveTokens', 'maxTurnDurationMs', 'finalizeSteps', 'maxSteps',
  'maxToolCalls', 'maxConsecutiveToolErrors', 'repeatToolLimit', 'toolCycleLimit', 'maxToolDurationMs',
  'consecutiveToolErrorWarningAt', 'repeatToolWarningAt', 'toolCycleWarningAt', 'maxToolCycleLength',
  'maxParallel', 'maxToolResultBytes', 'maxToolResultTokens', 'toolTeardownTimeoutMs',
] as const

const FIRST_ERRORS = [
  "maxTotalTokens must be a positive safe integer or 'auto'",
  'finalReportReserveTokens must be a non-negative safe integer below maxTotalTokens',
  "maxTurnDurationMs must be a positive safe integer or 'auto'",
  'finalizeSteps must be a safe integer from 0 to 8',
] as const
const LAST_ERRORS = [
  "toolResultOverflow must be 'auto', 'truncate', or 'spill'",
  "onExhausted must be 'force-final-answer', 'stop', or 'continue'",
  'maxToolDurationMs must not exceed 2147483647ms',
  'repeatToolLimit must be >= repeatToolWarningAt',
  'toolCycleLimit must be >= toolCycleWarningAt',
] as const

const ownDescriptor = Reflect.getOwnPropertyDescriptor
const originalNumber = Number
const safeInteger = Number.isSafeInteger
const finite = Number.isFinite
const includes = Array.prototype.includes
const iterator = Array.prototype[Symbol.iterator]
const Facts = Float64Array

function usesOriginalBoundsIntrinsics(): boolean {
  return ownDescriptor(globalThis, 'Number')?.value === originalNumber
    && ownDescriptor(originalNumber, 'isSafeInteger')?.value === safeInteger
    && ownDescriptor(originalNumber, 'isFinite')?.value === finite
    && ownDescriptor(Array.prototype, 'includes')?.value === includes
    && ownDescriptor(Array.prototype, Symbol.iterator)?.value === iterator
}

function boundError(code: number): string | undefined {
  if (code <= FIRST_ERRORS.length) return FIRST_ERRORS[code - 1]
  const key = LIMIT_FACTS[code - 1]
  if (key !== undefined) {
    return code <= 10
      ? `${key} must be a positive safe integer or 'auto'`
      : `${key} must be a positive safe integer`
  }
  return LAST_ERRORS[code - LIMIT_FACTS.length - 1]
}

function boundFact(value: unknown): number {
  if (value === 'auto') return Infinity
  return typeof value === 'number' && finite(value) ? value : Number.NaN
}

function modeFact(value: unknown): string {
  return typeof value === 'string' && value.length <= 18 ? value : ''
}

export function validateCapturedTurnBounds(bounds: TurnBounds): boolean {
  const validate = getRustRuntime()?.validateTurnBoundFacts
  if (validate === undefined || !usesOriginalBoundsIntrinsics()) return false
  const facts = new Facts(LIMIT_FACTS.length)
  for (let index = 0; index < LIMIT_FACTS.length; index++) {
    facts[index] = boundFact(bounds[LIMIT_FACTS[index]!])
  }
  const code = validate(facts, modeFact(bounds.toolResultOverflow), modeFact(bounds.onExhausted))
  if (code !== 0) throw new RangeError(boundError(code))
  return true
}
