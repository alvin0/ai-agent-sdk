import type { RustRuntime } from '../../internal/rust-runtime/index.ts'
import type { Message } from '../../message/index.ts'
import type { HistoryEvent } from './types.ts'
import { isRecord, usageTokenFields } from './validation-primitives.ts'

export type HistoryMetadataValidator = RustRuntime['validateHistoryMetadata']

type EventOf<Kind extends HistoryEvent['kind']> = Extract<HistoryEvent, { kind: Kind }>

const phase = { assistant: 1, toolCall: 2, toolResult: 3, prune: 4, summary: 5, endMetrics: 6 } as const

export function validateCapturedAssistant(
  event: EventOf<'assistant'>, path: string, validate: HistoryMetadataValidator,
): void {
  const interrupted = optionalTrue(event.interrupted)
  const result = validate(phase.assistant, new Float64Array([
    interrupted, ...usageFacts(event.usage), optionalNumber(event.omittedImages),
  ]))
  if (result === 1) throw new TypeError(path + '.interrupted must be true when present')
  if (result === 9) throw new TypeError(path + '.omittedImages must be a positive integer when present')
  checkUsage(result - 1, path + '.usage')
}

export function validateCapturedToolCall(
  event: EventOf<'tool-call'>, path: string, duplicate: boolean, validate: HistoryMetadataValidator,
): void {
  switch (validate(phase.toolCall, new Float64Array([
    Number(duplicate), trimmedUnits(event.name), Number(typeof event.rawArguments === 'string'),
  ]))) {
    case 1: throw new TypeError("duplicate tool-call event id '" + event.callId + "'")
    case 2: throw new TypeError(path + '.name must be a non-empty string')
    case 3: throw new TypeError(path + '.rawArguments must be a string')
  }
}

export function validateCapturedToolCorrelation(
  message: Message, callId: string, path: string, validate: HistoryMetadataValidator,
): void {
  const block = message.content[0]
  const source = message.source
  const sourceMatches = source.kind === 'tool' && source.callId === callId
  const isResult = block?.type === 'tool-result'
  switch (validate(phase.toolResult, new Float64Array([
    Number(sourceMatches), Number(message.role === 'user'), message.content.length,
    Number(isResult), Number(isResult && block.toolCallId === callId),
  ]))) {
    case 1: throw new TypeError(path + '.source.callId must match its tool-result event')
    case 2: throw new TypeError(path + ' must carry exactly one matching tool-result block')
  }
}

export function validateCapturedPrune(
  event: EventOf<'compaction-prune'>, path: string, seq: number, validate: HistoryMetadataValidator,
): void {
  switch (validate(phase.prune, new Float64Array([
    numberFact(event.originalSeq), seq, numberFact(event.charsBefore), numberFact(event.charsAfter),
  ]))) {
    case 1: throw new TypeError(path + '.originalSeq must be a positive integer')
    case 2: throw new TypeError(path + '.originalSeq must reference an earlier entry')
    case 3: throw new TypeError(path + '.charsBefore must be a non-negative integer')
    case 4: throw new TypeError(path + '.charsAfter must be a non-negative integer')
    case 5: throw new TypeError(path + '.charsAfter cannot exceed charsBefore')
  }
}

export function validateCapturedSummary(
  event: EventOf<'compaction-summary'>, path: string, validate: HistoryMetadataValidator,
): void {
  const result = validate(phase.summary, new Float64Array([
    numberFact(event.estimatedTokensBefore), numberFact(event.estimatedTokensAfter),
    trimmedUnits(event.provider), trimmedUnits(event.model), ...usageFacts(event.usage),
  ]))
  switch (result) {
    case 1: throw new TypeError(path + '.estimatedTokensBefore must be a non-negative integer')
    case 2: throw new TypeError(path + '.estimatedTokensAfter must be a non-negative integer')
    case 3: throw new TypeError(path + '.estimatedTokensAfter cannot exceed estimatedTokensBefore')
    case 4: throw new TypeError(path + '.provider must be a non-empty string')
    case 5: throw new TypeError(path + '.model must be a non-empty string')
    default: checkUsage(result - 5, path + '.usage')
  }
}

export function validateCapturedEndMetrics(
  event: EventOf<'compaction-end'>, path: string, validate: HistoryMetadataValidator,
): void {
  switch (validate(phase.endMetrics, new Float64Array([
    optionalNumber(event.thresholdTokens), optionalNumber(event.estimatedNonCompactableTokens),
    backoffCode(event.backoffReason), optionalNumber(event.cooldownSteps),
  ]))) {
    case 1: throw new TypeError(path + '.thresholdTokens must be a positive integer')
    case 2: throw new TypeError(path + '.estimatedNonCompactableTokens must be a non-negative integer')
    case 3: throw new TypeError(path + '.backoffReason is invalid')
    case 4: throw new TypeError(path + '.cooldownSteps must be a positive integer')
    case 5: throw new TypeError(path + '.backoffReason and cooldownSteps must be set together')
    case 6: throw new TypeError(path + '.backoffReason requires thresholdTokens')
  }
}

function usageFacts(usage: unknown): readonly number[] {
  if (!isRecord(usage)) return [usage === undefined ? 0 : 2, 0, 0, 0, 0, 0, 0]
  return [1, ...usageTokenFields.map(field => optionalNumber(usage[field]))]
}

function checkUsage(code: number, path: string): void {
  if (code === 1) throw new TypeError(path + ' must be an object')
  if (code >= 2) throw new TypeError(path + '.' + usageTokenFields[code - 2] + ' must be a non-negative integer')
}

function numberFact(value: unknown): number {
  return typeof value === 'number' ? value : Number.NaN
}

function optionalNumber(value: unknown): number {
  if (value === undefined) return Number.NEGATIVE_INFINITY
  return value === Number.NEGATIVE_INFINITY ? Number.NaN : numberFact(value)
}

function trimmedUnits(value: unknown): number { return typeof value === 'string' ? value.trim().length : 0 }

function backoffCode(value: unknown): number {
  switch (value) {
    case undefined: return 0
    case 'low-savings': return 1
    case 'unreachable-threshold': return 2
    default: return 3
  }
}

function optionalTrue(value: unknown): number {
  if (value === undefined) return 0
  return value === true ? 1 : 2
}
