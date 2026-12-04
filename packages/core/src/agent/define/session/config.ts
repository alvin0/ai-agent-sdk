import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'
import { type AgentRuntimeLimits, type AgentSessionOptions } from './types.ts'
import { History } from '../../history/history.ts'
import { timeoutValue } from '../../../platform/config.ts'
import { resolveImageRetention } from '../../history/image-retention.ts'
import { resolveToolErrorRendering } from '../../tool/errors.ts'

export function resolveRuntimeLimits(input: AgentRuntimeLimits | undefined): Readonly<AgentRuntimeLimits> {
  if (input === undefined) return Object.freeze({})
  const values = { ...input }
  if (!validateCapturedLimits(values)) validateCompatibleLimits(values)
  return Object.freeze(values)
}

function validateCompatibleLimits(values: AgentRuntimeLimits): void {
  validateTokenBudget(values)
  validateFinalizationBudget(values)
  validateRunTimeouts(values)
  validateNumericLimits(values)
  validateLimitModes(values)
  validateRepeatLimits(values)
}

function validateTokenBudget(values: AgentRuntimeLimits): void {
  if (values.maxTotalTokens !== undefined && values.maxTotalTokens !== 'auto'
    && (!Number.isSafeInteger(values.maxTotalTokens) || values.maxTotalTokens < 1)) {
    throw new RangeError(FIRST_LIMIT_ERRORS[0])
  }
}

function validateFinalizationBudget(values: AgentRuntimeLimits): void {
  if (values.finalReportReserveTokens !== undefined
    && (!Number.isSafeInteger(values.finalReportReserveTokens) || values.finalReportReserveTokens < 0
      || (typeof values.maxTotalTokens === 'number' && values.finalReportReserveTokens >= values.maxTotalTokens))) {
    throw new RangeError(FIRST_LIMIT_ERRORS[1])
  }
  if (values.finalizeSteps !== undefined
    && (!Number.isSafeInteger(values.finalizeSteps) || values.finalizeSteps < 0 || values.finalizeSteps > 8)) {
    throw new RangeError(FIRST_LIMIT_ERRORS[2])
  }
}

function validateRunTimeouts(values: AgentRuntimeLimits): void {
  if (values.maxTurnDurationMs !== undefined && values.maxTurnDurationMs !== 'auto'
    && (!Number.isSafeInteger(values.maxTurnDurationMs) || values.maxTurnDurationMs < 1)) {
    throw new RangeError(FIRST_LIMIT_ERRORS[3])
  }
  if (values.userInputTimeoutMs !== undefined
    && (!Number.isSafeInteger(values.userInputTimeoutMs) || values.userInputTimeoutMs < 1
      || values.userInputTimeoutMs > 2_147_483_647)) {
    throw new RangeError(FIRST_LIMIT_ERRORS[4])
  }
}

const OPT_IN_LIMITS: ReadonlySet<string> = new Set(['modelTimeoutMs', 'maxToolDurationMs',
  'maxConsecutiveToolErrors', 'repeatToolLimit', 'toolCycleLimit', 'hookTimeoutMs'])

const NUMERIC_LIMITS = [
    'teardownTimeoutMs', 'modelTimeoutMs', 'modelIdleTimeoutMs', 'maxModelRequestBytes',
    'maxModelResponseBytes', 'maxModelStreamEvents', 'maxToolResultBytes',
    'maxToolDurationMs', 'toolTeardownTimeoutMs', 'maxParallelToolCalls',
    'maxConsecutiveToolErrors', 'consecutiveToolErrorWarningAt', 'repeatToolWarningAt', 'repeatToolLimit',
    'toolCycleWarningAt', 'toolCycleLimit', 'maxToolCycleLength', 'maxToolResultTokens',
    'hookTimeoutMs', 'hookTeardownTimeoutMs', 'memoryOperationTimeoutMs',
    'observerTimeoutMs',
] as const

const LIMIT_FACTS = [
  'maxTotalTokens', 'finalReportReserveTokens', 'finalizeSteps', 'maxTurnDurationMs', 'userInputTimeoutMs',
  ...NUMERIC_LIMITS,
] as const
const LIMIT_MODE_FIELDS = ['toolResultOverflow', 'onExhausted'] as const

const FIRST_LIMIT_ERRORS = [
  "agent runtimeLimits.maxTotalTokens must be a positive safe integer or 'auto'",
  'agent runtimeLimits.finalReportReserveTokens must be a non-negative safe integer below maxTotalTokens',
  'agent runtimeLimits.finalizeSteps must be a safe integer from 0 to 8',
  "agent runtimeLimits.maxTurnDurationMs must be a positive safe integer or 'auto'",
  'agent runtimeLimits.userInputTimeoutMs must be a positive safe integer up to 2147483647',
] as const
const LAST_LIMIT_ERRORS = [
  'Timeout must be a bounded integer number of milliseconds',
  "agent runtimeLimits.toolResultOverflow must be 'auto', 'truncate', or 'spill'",
  "agent runtimeLimits.onExhausted must be 'force-final-answer', 'stop', or 'continue'",
  'agent runtimeLimits.repeatToolLimit must be >= repeatToolWarningAt',
  'agent runtimeLimits.toolCycleLimit must be >= toolCycleWarningAt',
] as const

function limitError(result: number): string | undefined {
  if (result <= FIRST_LIMIT_ERRORS.length) return FIRST_LIMIT_ERRORS[result - 1]
  const index = result - FIRST_LIMIT_ERRORS.length - 1
  const numericKey = NUMERIC_LIMITS[index]
  if (numericKey !== undefined) return `agent runtimeLimits.${numericKey} must be a positive safe integer`
  return LAST_LIMIT_ERRORS[index - NUMERIC_LIMITS.length]
}

// Absent facts and the 'auto' literal are distinct from unsupported infinities.
function limitFact(value: unknown): number {
  if (value === undefined) return -Infinity
  if (value === 'auto') return Infinity
  return typeof value === 'number' && finite(value) ? value : Number.NaN
}

function modeFact(value: unknown): string {
  if (value === undefined) return ''
  return typeof value === 'string' ? ':' + value : ':'
}

const hasOwn = Object.hasOwn
const ownDescriptor = Reflect.getOwnPropertyDescriptor
const originalNumber = Number
const safeInteger = Number.isSafeInteger
const finite = Number.isFinite
const FactArray = Float64Array
const arrayIterator = Array.prototype[Symbol.iterator]
const arrayIncludes = Array.prototype.includes
const stringEndsWith = String.prototype.endsWith
const setHas = Set.prototype.has

function usesOriginalNumber(): boolean {
  return Number === originalNumber && ownDescriptor(Number, 'isSafeInteger')?.value === safeInteger
}

function usesOriginalLimitIntrinsics(): boolean {
  return usesOriginalNumber()
    && ownDescriptor(Array.prototype, Symbol.iterator)?.value === arrayIterator
    && ownDescriptor(Array.prototype, 'includes')?.value === arrayIncludes
    && ownDescriptor(String.prototype, 'endsWith')?.value === stringEndsWith
    && ownDescriptor(Set.prototype, 'has')?.value === setHas
}

function hasInheritedLimit(values: AgentRuntimeLimits): boolean {
  for (const key of LIMIT_FACTS) if (!hasOwn(values, key) && key in values) return true
  for (const key of LIMIT_MODE_FIELDS) if (!hasOwn(values, key) && key in values) return true
  return false
}

function validateCapturedLimits(values: AgentRuntimeLimits): boolean {
  const decide = getRustRuntime()?.validateSessionLimitFacts
  if (decide === undefined || !usesOriginalLimitIntrinsics() || hasInheritedLimit(values)) return false
  const facts = new FactArray(LIMIT_FACTS.length)
  for (let index = 0; index < LIMIT_FACTS.length; index++) facts[index] = limitFact(values[LIMIT_FACTS[index]!])
  const result = decide(facts, modeFact(values.toolResultOverflow), modeFact(values.onExhausted))
  if (result === 0) return true
  const message = limitError(result)
  if (message === undefined) return false
  throw new RangeError(message)
}

function validateNumericLimits(values: AgentRuntimeLimits): void {
  for (const key of NUMERIC_LIMITS) {
    const value = values[key]
    // 'auto' leaves an opt-in limit off.
    if (value === 'auto' && OPT_IN_LIMITS.has(key)) continue
    if (value === 'auto') throw new RangeError(`agent runtimeLimits.${key} must be a positive safe integer`)
    if (value !== undefined && key.endsWith('Ms')) timeoutValue(value)
    if (value !== undefined && (!Number.isSafeInteger(value) || value < 1)) {
      throw new RangeError(`agent runtimeLimits.${key} must be a positive safe integer`)
    }
  }
}

function validateLimitModes(values: AgentRuntimeLimits): void {
  if (values.toolResultOverflow !== undefined
    && !['auto', 'truncate', 'spill'].includes(values.toolResultOverflow)) {
    throw new RangeError(LAST_LIMIT_ERRORS[1])
  }
  if (values.onExhausted !== undefined
    && !['force-final-answer', 'stop', 'continue'].includes(values.onExhausted)) {
    throw new RangeError(LAST_LIMIT_ERRORS[2])
  }
}

function validateRepeatLimits(values: AgentRuntimeLimits): void {
  const repeat = values.repeatToolLimit
  if (typeof repeat === 'number' && repeat < (values.repeatToolWarningAt ?? 3)) {
    throw new RangeError(LAST_LIMIT_ERRORS[3])
  }
  const cycle = values.toolCycleLimit
  if (typeof cycle === 'number' && cycle < (values.toolCycleWarningAt ?? 2)) {
    throw new RangeError(LAST_LIMIT_ERRORS[4])
  }
}

export function normalizeSessionOptions(options: AgentSessionOptions): AgentSessionOptions {
  const historyLimits = freezeObject(options.historyLimits)
  if (options.history !== undefined && historyLimits !== undefined) void new History(historyLimits)
  const imageRetention = resolveImageRetention(options.imageRetention)
  const toolErrorRendering = resolveToolErrorRendering(options.toolErrorRendering)
  const compaction = options.compaction === false ? false : freezeObject(options.compaction)
  const trace = freezeObject(options.trace)
  const team = freezeObject(options.team)
  const ledgerLimits = freezeObject(options.ledgerLimits)
  const eventBufferLimits = freezeObject(options.eventBufferLimits)
  return Object.freeze({
    ...options,
    ...optional('historyLimits', historyLimits), ...optional('compaction', compaction),
    ...optional('imageRetention', imageRetention), ...optional('toolErrorRendering', toolErrorRendering),
    ...optional('trace', trace), ...optional('team', team), ...optional('ledgerLimits', ledgerLimits),
    ...optional('eventBufferLimits', eventBufferLimits),
    ...(options.skills === undefined ? {} : { skills: Object.freeze([...options.skills]) }),
    ...(Array.isArray(options.tools) ? { tools: Object.freeze([...options.tools]) } : {}),
    ...(options.interceptors === undefined ? {} : { interceptors: Object.freeze([...options.interceptors]) }),
  })
}

function freezeObject<T extends object>(value: T | undefined): Readonly<T> | undefined {
  return value === undefined ? undefined : Object.freeze({ ...value })
}

function optional(key: string, value: unknown): Record<string, unknown> {
  return value === undefined ? {} : { [key]: value }
}
