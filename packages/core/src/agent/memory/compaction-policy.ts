import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { AgentCompactionConfig, AgentCompactionOptions } from './compaction-config.ts'

const PRESENCE_FACTS = [
  'retainRatio', 'retainTokens', 'summarizationProvider', 'summarizationModel', 'summaryTimeoutMs',
] as const
const VALUE_FACTS = [
  'auto', 'maxInputTokens', 'thresholdRatio', 'retainRatio', 'retainTokens',
  'summarizationProvider', 'summarizationModel', 'summarizationEffort',
  'maxSummaryTokens', 'compactionRetries', 'maxOverflowRetries', 'maxSummaryInputChars',
  'maxSummaryRequestChars', 'maxSummaryRequestBytes', 'maxSummaryResponseBytes', 'maxSummaryStreamEvents',
  'summaryTimeoutMs', 'teardownTimeoutMs', 'maxToolResultChars',
] as const

const ERROR_MESSAGES = [
  'agent compaction retainRatio and retainTokens are mutually exclusive',
  'agent compaction summarizationProvider and summarizationModel must be set together',
  'agent compaction thresholdRatio must be > 0 and < 1',
  'agent compaction retainRatio must be > 0 and < 1',
  'agent compaction retainRatio must be lower than thresholdRatio',
  'agent compaction maxInputTokens must be a positive safe integer',
  'agent compaction retainTokens must be a non-negative safe integer',
  'agent compaction summarizationProvider must be non-empty',
  'agent compaction summarizationModel must be non-empty',
  'agent compaction summarizationEffort must be non-empty',
  'agent compaction maxSummaryTokens must be a positive safe integer',
  'agent compaction compactionRetries must be a non-negative safe integer',
  'agent compaction maxOverflowRetries must be a non-negative safe integer',
  'agent compaction maxSummaryInputChars must be a positive safe integer',
  'agent compaction maxSummaryRequestChars must be a positive safe integer',
  'agent compaction maxSummaryRequestBytes must be a positive safe integer',
  'agent compaction maxSummaryResponseBytes must be a positive safe integer',
  'agent compaction maxSummaryStreamEvents must be a positive safe integer',
  'Timeout must be a bounded integer number of milliseconds',
  'agent compaction maxToolResultChars must be a positive safe integer',
] as const

const ownDescriptor = Reflect.getOwnPropertyDescriptor
const originalNumber = Number
const safeInteger = Number.isSafeInteger
const finite = Number.isFinite
const isNaN = Number.isNaN
const invalid = Number.NaN

function compactionError(code: number): never {
  const message = ERROR_MESSAGES[code - 1]
  if (code === 1 || code === 2 || (code >= 8 && code <= 10)) throw new TypeError(message)
  throw new RangeError(message)
}

type Captured = Record<keyof AgentCompactionConfig, unknown>

function captureFact(
  input: AgentCompactionOptions | undefined, values: Captured, fact: number, fallback: number,
): number {
  if (fact < PRESENCE_FACTS.length) return input?.[PRESENCE_FACTS[fact]!] === undefined ? 0 : 1
  const index = fact - PRESENCE_FACTS.length
  if (index === VALUE_FACTS.length) return compareRatios(values)
  const field = VALUE_FACTS[index]!
  return captureValue(values, field, input?.[field], fallback)
}

function captureValue(values: Captured, field: keyof Captured, raw: unknown, fallback: number): number {
  if (field === 'auto') {
    values[field] = raw ?? fallback !== 0
    return 0
  }
  if (field === 'summarizationProvider' || field === 'summarizationModel' || field === 'summarizationEffort') {
    const value = raw as string | undefined
    values[field] = value
    return value !== undefined && value.trim().length === 0 ? 1 : 0
  }
  const value = isNaN(fallback) ? raw : raw ?? fallback
  values[field] = value
  return numericFact(field, value)
}

function numericFact(field: keyof Captured, value: unknown): number {
  if (value === undefined && (field === 'maxInputTokens' || field === 'retainTokens')) return -Infinity
  if (field === 'thresholdRatio' || field === 'retainRatio') return ratioFact(value as number, Number)
  return integerFact(field, value as number, Number)
}

function originalFinite(value: unknown): number {
  return typeof value === 'number' && finite(value) ? value : invalid
}

function ratioFact(value: number, Number: NumberConstructor): number {
  if (Number === originalNumber && ownDescriptor(Number, 'isFinite')?.value === finite) {
    return originalFinite(value)
  }
  return Number.isFinite(value) && !(value <= 0 || value >= 1) ? Infinity : invalid
}

function integerFact(field: keyof Captured, value: number, Number: NumberConstructor): number {
  if (Number === originalNumber && ownDescriptor(Number, 'isSafeInteger')?.value === safeInteger) {
    return originalFinite(value)
  }
  if (!Number.isSafeInteger(value)) return invalid
  return compatibleInteger(field, value)
}

function compatibleInteger(field: keyof Captured, value: number): number {
  if (field === 'summaryTimeoutMs' || field === 'teardownTimeoutMs') {
    return value < 1 || value > 2_147_483_647 ? invalid : Infinity
  }
  const minimum = field === 'retainTokens' || field === 'compactionRetries' || field === 'maxOverflowRetries' ? 0 : 1
  return value < minimum ? invalid : Infinity
}

function compareRatios(values: Captured): number {
  return (values.retainRatio as number) >= (values.thresholdRatio as number) ? 1 : 0
}

function assembleConfig(values: Captured): AgentCompactionConfig {
  return {
    auto: values.auto, maxInputTokens: values.maxInputTokens, thresholdRatio: values.thresholdRatio,
    retainRatio: values.retainRatio, retainTokens: values.retainTokens,
    summarizationProvider: values.summarizationProvider, summarizationModel: values.summarizationModel,
    summarizationEffort: values.summarizationEffort,
    maxSummaryTokens: values.maxSummaryTokens, compactionRetries: values.compactionRetries,
    maxOverflowRetries: values.maxOverflowRetries, maxSummaryInputChars: values.maxSummaryInputChars,
    maxSummaryRequestChars: values.maxSummaryRequestChars, maxSummaryRequestBytes: values.maxSummaryRequestBytes,
    maxSummaryResponseBytes: values.maxSummaryResponseBytes, maxSummaryStreamEvents: values.maxSummaryStreamEvents,
    ...'summaryTimeoutMs' in values ? { summaryTimeoutMs: values.summaryTimeoutMs } : {},
    teardownTimeoutMs: values.teardownTimeoutMs, maxToolResultChars: values.maxToolResultChars,
  } as AgentCompactionConfig
}

export function rustCompactionConfig(input: AgentCompactionOptions | undefined): AgentCompactionConfig | undefined {
  const validate = getRustRuntime()?.validateCompactionConfig
  if (validate === undefined) return undefined
  const values = { __proto__: null } as unknown as Captured
  const code = validate((fact, fallback) => captureFact(input, values, fact, fallback))
  if (code !== 0) compactionError(code)
  return assembleConfig(values)
}
