import {
  validateCapturedAssistant, validateCapturedEndMetrics, validateCapturedPrune, validateCapturedSummary,
  validateCapturedToolCall, validateCapturedToolCorrelation, type HistoryMetadataValidator,
} from './event-metadata.ts'
import type { HistoryEvent } from './types.ts'
import { validateMessage, validateToolResultMessage, validateToolExecutionResult } from './validation-content.ts'
import { nonEmptyString, positiveInteger, nonNegativeInteger, validateIsoTimestamp,
  validateSeqTargets, validateUsage, type SnapshotValidationState } from './validation-primitives.ts'
import { COMPACTION, COMPACTION_STATE, END_FACT, OUTCOME, type HistoryAdmissionIndex } from './validation-index.ts'

export function validateHistoryEvent(
  event: HistoryEvent,
  seq: number,
  state: SnapshotValidationState,
  metadata?: HistoryMetadataValidator,
): void {
  const path = `history entry ${seq} ${event.kind}`
  switch (event.kind) {
    case 'user': return validateUserEvent(event, path, state)
    case 'assistant': return validateAssistantEvent(event, path, state, metadata)
    case 'tool-call': return validateToolCallEvent(event, path, state, metadata)
    case 'tool-result': return validateToolResultEvent(event, path, state, metadata)
    case 'compaction-start': return validateCompactionStartEvent(event, path, state)
    case 'compaction-prune': return validateCompactionPruneEvent(event, path, seq, metadata)
    case 'compaction-summary': return validateCompactionSummaryEvent(event, path, { seq, state, metadata })
    case 'compaction-end': return validateCompactionEndEvent(event, path, state, metadata)
  }
}

function validateUserEvent(
  event: Extract<HistoryEvent, { kind: 'user' }>, path: string, state: SnapshotValidationState,
): void {
  validateMessage(event.message, `${path}.message`, state)
}

function validateAssistantEvent(
  event: Extract<HistoryEvent, { kind: 'assistant' }>, path: string, state: SnapshotValidationState,
  metadata?: HistoryMetadataValidator,
): void {
  validateMessage(event.message, `${path}.message`, state)
  if (metadata !== undefined) return validateCapturedAssistant(event, path, metadata)
  if (event.interrupted !== undefined && event.interrupted !== true) {
    throw new TypeError(`${path}.interrupted must be true when present`)
  }
  if (event.usage !== undefined) validateUsage(event.usage, `${path}.usage`)
  if (event.omittedImages !== undefined && (!Number.isSafeInteger(event.omittedImages) || event.omittedImages < 1)) {
    throw new TypeError(`${path}.omittedImages must be a positive integer when present`)
  }
}

function validateToolCallEvent(
  event: Extract<HistoryEvent, { kind: 'tool-call' }>, path: string, state: SnapshotValidationState,
  metadata?: HistoryMetadataValidator,
): void {
  const callId = nonEmptyString(event.callId, `${path}.callId`)
  if (metadata !== undefined) {
    validateCapturedToolCall(event, path, state.toolCallEventIds.has(callId), metadata)
    state.toolCallEventIds.add(callId)
    return
  }
  if (state.toolCallEventIds.has(callId)) throw new TypeError(`duplicate tool-call event id '${callId}'`)
  state.toolCallEventIds.add(callId)
  nonEmptyString(event.name, `${path}.name`)
  if (typeof event.rawArguments !== 'string') throw new TypeError(`${path}.rawArguments must be a string`)
}

function validateToolResultEvent(
  event: Extract<HistoryEvent, { kind: 'tool-result' }>, path: string, state: SnapshotValidationState,
  metadata?: HistoryMetadataValidator,
): void {
  const callId = nonEmptyString(event.callId, `${path}.callId`)
  validateMessage(event.message, `${path}.message`, state)
  if (metadata === undefined) validateToolResultMessage(event.message, callId, `${path}.message`)
  else validateCapturedToolCorrelation(event.message, callId, `${path}.message`, metadata)
  validateToolExecutionResult(event.result, `${path}.result`)
}

function validateCompactionStartEvent(
  event: Extract<HistoryEvent, { kind: 'compaction-start' }>, path: string, state: SnapshotValidationState,
): void {
  const id = nonEmptyString(event.compactionId, `${path}.compactionId`)
  requireCompaction(state.index, id, COMPACTION.start, path)
  if (!['pressure', 'context-overflow', 'manual'].includes(event.trigger)) {
    throw new TypeError(`${path}.trigger is invalid`)
  }
  validateIsoTimestamp(event.at, `${path}.at`)
  state.index.recordCompaction(id, COMPACTION.start)
}

function requireCompaction(index: HistoryAdmissionIndex, id: string, action: number, path: string): void {
  switch (index.compactionGuard(id, action)) {
    case COMPACTION_STATE.missing: throw new TypeError(`${path} has no matching compaction-start`)
    case COMPACTION_STATE.duplicateStart: throw new TypeError(`duplicate compaction id '${id}'`)
    case COMPACTION_STATE.duplicateSummary: throw new TypeError(`duplicate compaction summary for '${id}'`)
    case COMPACTION_STATE.afterEnd: throw new TypeError(`${path} appears after compaction-end`)
    case COMPACTION_STATE.duplicateEnd: throw new TypeError(`duplicate compaction end for '${id}'`)
  }
}

function validateCompactionPruneEvent(
  event: Extract<HistoryEvent, { kind: 'compaction-prune' }>, path: string, seq: number,
  metadata?: HistoryMetadataValidator,
): void {
  nonEmptyString(event.callId, `${path}.callId`)
  if (metadata !== undefined) return validateCapturedPrune(event, path, seq, metadata)
  positiveInteger(event.originalSeq, `${path}.originalSeq`)
  if (event.originalSeq >= seq) throw new TypeError(`${path}.originalSeq must reference an earlier entry`)
  nonNegativeInteger(event.charsBefore, `${path}.charsBefore`)
  nonNegativeInteger(event.charsAfter, `${path}.charsAfter`)
  if (event.charsAfter > event.charsBefore) throw new TypeError(`${path}.charsAfter cannot exceed charsBefore`)
}

function validateCompactionSummaryEvent(
  event: Extract<HistoryEvent, { kind: 'compaction-summary' }>, path: string,
  context: { seq: number; state: SnapshotValidationState; metadata: HistoryMetadataValidator | undefined },
): void {
  const { seq, state, metadata } = context
  const id = nonEmptyString(event.compactionId, `${path}.compactionId`)
  requireCompaction(state.index, id, COMPACTION.summary, path)
  nonEmptyString(event.summary, `${path}.summary`)
  validateSeqTargets(event.shadowedSeqs, seq, `${path}.shadowedSeqs`)
  const missing = state.index.firstInvisible(event.shadowedSeqs, false)
  if (missing >= 0) {
    throw new TypeError(`${path}.shadowedSeqs references non-visible message ${event.shadowedSeqs[missing]}`)
  }
  if (metadata === undefined) validateCompactionSummaryMetrics(event, path)
  else validateCapturedSummary(event, path, metadata)
  state.index.recordCompaction(id, COMPACTION.summary)
}

function validateCompactionSummaryMetrics(
  event: Extract<HistoryEvent, { kind: 'compaction-summary' }>, path: string,
): void {
  nonNegativeInteger(event.estimatedTokensBefore, `${path}.estimatedTokensBefore`)
  nonNegativeInteger(event.estimatedTokensAfter, `${path}.estimatedTokensAfter`)
  if (event.estimatedTokensAfter > event.estimatedTokensBefore) {
    throw new TypeError(`${path}.estimatedTokensAfter cannot exceed estimatedTokensBefore`)
  }
  nonEmptyString(event.provider, `${path}.provider`)
  nonEmptyString(event.model, `${path}.model`)
  if (event.usage !== undefined) validateUsage(event.usage, `${path}.usage`)
}

function validateCompactionEndEvent(
  event: Extract<HistoryEvent, { kind: 'compaction-end' }>, path: string, state: SnapshotValidationState,
  metadata?: HistoryMetadataValidator,
): void {
  const id = nonEmptyString(event.compactionId, `${path}.compactionId`)
  requireCompaction(state.index, id, COMPACTION.end, path)
  if (!['completed', 'failed'].includes(event.status)) throw new TypeError(`${path}.status is invalid`)
  validateIsoTimestamp(event.at, `${path}.at`)
  if (metadata === undefined) validateCompactionEndMetrics(event, path)
  else validateCapturedEndMetrics(event, path, metadata)
  validateCompactionEndOutcome(event, path, state.index, id)
  state.index.recordCompaction(id, COMPACTION.end)
}

type CompactionEndEvent = Extract<HistoryEvent, { kind: 'compaction-end' }>

function validateCompactionEndMetrics(event: CompactionEndEvent, path: string): void {
  if (event.thresholdTokens !== undefined) positiveInteger(event.thresholdTokens, `${path}.thresholdTokens`)
  if (event.estimatedNonCompactableTokens !== undefined) {
    nonNegativeInteger(event.estimatedNonCompactableTokens, `${path}.estimatedNonCompactableTokens`)
  }
  if (event.backoffReason !== undefined
    && !['low-savings', 'unreachable-threshold'].includes(event.backoffReason)) {
    throw new TypeError(`${path}.backoffReason is invalid`)
  }
  if (event.cooldownSteps !== undefined) positiveInteger(event.cooldownSteps, `${path}.cooldownSteps`)
  if ((event.backoffReason === undefined) !== (event.cooldownSteps === undefined)) {
    throw new TypeError(`${path}.backoffReason and cooldownSteps must be set together`)
  }
  if (event.backoffReason !== undefined && event.thresholdTokens === undefined) {
    throw new TypeError(`${path}.backoffReason requires thresholdTokens`)
  }
}

function endFacts(event: CompactionEndEvent, path: string): number {
  if (event.status === 'completed') {
    return END_FACT.completed | (event.error === undefined ? 0 : END_FACT.hasError)
  }
  nonEmptyString(event.error, `${path}.error`)
  return event.backoffReason !== undefined || event.thresholdTokens !== undefined
    || event.estimatedNonCompactableTokens !== undefined ? END_FACT.hasMetrics : 0
}

function validateCompactionEndOutcome(
  event: CompactionEndEvent, path: string, index: HistoryAdmissionIndex, id: string,
): void {
  switch (index.compactionOutcome(id, endFacts(event, path))) {
    case OUTCOME.noSummary: throw new TypeError(`${path} completed without a compaction-summary`)
    case OUTCOME.unexpectedError: throw new TypeError(`${path}.error is only valid for failed compaction`)
    case OUTCOME.failedWithMetrics: throw new TypeError(`${path} failed compaction cannot carry completed metrics`)
  }
}
