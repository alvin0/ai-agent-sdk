import type { WireOutputItem } from './wire.ts'
import type { ItemKind } from './stream-items.ts'
import { MODEL_ERROR_CODES, ModelError } from '@alvin0/ai-agent-sdk-core'
import { TextAccumulator, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import type { ImageMediaType } from '@alvin0/ai-agent-sdk-core'
import type { FinishReason } from '@alvin0/ai-agent-sdk-core'
import type { ProtocolStreamChunk } from './contract.ts'
import type { WireErrorBody, WireStreamEvent } from './wire.ts'
import { textPhase, itemKind, nativeName, kindToBlockType, doneBlock, type OpenItem } from './stream-items.ts'
import { mapUsage } from './stream-usage.ts'
import { failedError } from './stream-errors.ts'
import { Completion, ItemKindCode, ReasoningPart } from './responses-state.ts'
import type { ResponsesStreamState } from './internal/response-wire-contract.ts'

export interface StreamState {
  open: Map<string, OpenItem>
  flow: ResponsesStreamState
  imageMediaType: ImageMediaType
  /** Text of the latest completed reasoning block. */
  lastReasoning: string | undefined
}

export function* translateEvent(
  state: StreamState, event: WireStreamEvent, displayName: string,
): Generator<ProtocolStreamChunk> {
  switch (event.type) {
    case 'response.output_item.added': yield* itemAdded(state, event); return
    case 'response.output_item.done': yield* itemDone(state, event); return
    case 'response.completed': yield* completed(state, event); return
    case 'response.incomplete': yield* incomplete(event, displayName); return
    case 'response.failed': yield* failed(event, displayName); return
    case 'error': yield* inlineError(event, displayName); return
    default: yield* deltaEvent(state, event); return
  }
}

function* itemAdded(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const item = event.item
  const id = item?.id ?? event.item_id
  const kind = itemKind(item?.type)
  if (item === undefined || id === undefined || kind === undefined) return
  if (state.open.has(id)) return
  const entry = createOpenItem(state, item, { id, kind })
  state.open.set(id, entry)
  yield { type: 'block-start', index: entry.index, blockType: kindToBlockType(kind) }
}

function* textDelta(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const entry = event.item_id === undefined ? undefined : state.open.get(event.item_id)
  if (entry === undefined || event.delta === undefined) return
  entry.text.append(event.delta)
  yield {
    type: 'text-delta', index: entry.index, text: event.delta,
    ...entry.phase === undefined ? {} : { phase: entry.phase },
  }
}

function* summaryDelta(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const entry = event.item_id === undefined ? undefined : state.open.get(event.item_id)
  if (entry === undefined || event.delta === undefined) return
  // A new summary paragraph starts; separate it from the previous one so the
  // assembled text does not run two thoughts together.
  const flags = partFlags(ReasoningPart.Summary, event.summary_index, entry.summaryIndex)
  const separator = state.flow.reasoningDelta(entry.index, flags) ? '\n\n' : ''
  entry.summaryIndex = event.summary_index
  const text = `${separator}${event.delta}`
  entry.text.append(text)
  yield { type: 'reasoning-delta', index: entry.index, text, kind: 'summary' }
}

function* reasoningDelta(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const entry = event.item_id === undefined ? undefined : state.open.get(event.item_id)
  if (entry === undefined || event.delta === undefined) return
  // A new raw-reasoning part: separate it the way the done item's parts are joined.
  const flags = partFlags(ReasoningPart.Content, event.content_index, entry.contentIndex)
  const separator = state.flow.reasoningDelta(entry.index, flags) ? '\n\n' : ''
  if (event.content_index !== undefined) entry.contentIndex = event.content_index
  const text = `${separator}${event.delta}`
  entry.text.append(text)
  yield { type: 'reasoning-delta', index: entry.index, text, kind: 'content' }
}

function partFlags(kind: number, current: unknown, previous: unknown): number {
  return kind | (current === undefined ? 0 : ReasoningPart.Supplied)
    | (current === previous ? 0 : ReasoningPart.Changed)
}

function* toolDelta(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const entry = event.item_id === undefined ? undefined : state.open.get(event.item_id)
  if (entry === undefined || event.delta === undefined) return
  entry.args.append(event.delta)
  yield {
    type: 'tool-call-delta',
    index: entry.index,
    id: ToolCallId(entry.callId),
    ...entry.name.length > 0 ? { name: entry.name } : {},
    argumentsDelta: event.delta,
  }
}

function* partialImage(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const itemId = event.item_id
  const entry = itemId === undefined ? undefined : state.open.get(itemId)
  if (itemId === undefined || entry === undefined || event.partial_image_b64 === undefined) return
  yield {
    type: 'image-delta',
    index: entry.index,
    itemId,
    data: event.partial_image_b64,
    mediaType: state.imageMediaType,
    ...event.partial_image_index === undefined
      ? {}
      : { partialIndex: event.partial_image_index },
  }
}

function* itemDone(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const item = event.item
  const id = item?.id ?? event.item_id
  const entry = id === undefined ? undefined : state.open.get(id)
  if (item === undefined || entry === undefined) return
  const block = doneBlock(item, entry, state.imageMediaType, state.flow)
  if (block === undefined) return
  if (block.type === 'text' && block.text.length > 0) state.flow.finishText(true)
  if (block.type === 'reasoning') state.lastReasoning = block.text
  yield { type: 'block-end', index: entry.index, block }
}

function* completed(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  const completion = state.flow.complete()
  if ((completion & Completion.RecoverJson) !== 0) yield* recoveredJsonAnswer(state)
  const usage = event.response?.usage ?? undefined
  const mapped = usage === undefined ? undefined : mapUsage(usage)
  if (mapped !== undefined) yield { type: 'usage', usage: mapped }
  // This API has no explicit stop reason. Tool calls in the output ARE the
  // signal that the turn expects results back, which is what an agent loop
  // branches on.
  const reason: FinishReason = (completion & Completion.ToolCalls) !== 0 ? { kind: 'tool-calls' } : { kind: 'stop' }
  yield { type: 'finish', reason }
}

/**
 * Recover a structured answer that a reasoning parser misfiled.
 *
 * vLLM-style servers running a reasoning parser alongside guided decoding can
 * put the whole JSON answer in the reasoning item and emit no message at all
 * (seen live on DeepSeek V4 behind FPT AI Marketplace). The caller asked for
 * JSON and is about to parse the text, so when the reasoning IS a JSON
 * document it is also emitted as the answer.
 */
function* recoveredJsonAnswer(state: StreamState): Generator<ProtocolStreamChunk> {
  const trimmed = state.lastReasoning?.trim()
  if (trimmed === undefined || !/^[[{]/.test(trimmed)) return
  try { JSON.parse(trimmed) } catch { return }
  const index = state.flow.recoverText()
  yield { type: 'block-start', index, blockType: 'text' }
  yield { type: 'text-delta', index, text: trimmed }
  yield { type: 'block-end', index, block: { type: 'text', text: trimmed } }
}

function* incomplete(event: WireStreamEvent, displayName: string): Generator<ProtocolStreamChunk> {
  const usage = event.response?.usage ?? undefined
  const mapped = usage === undefined ? undefined : mapUsage(usage)
  if (mapped !== undefined) yield { type: 'usage', usage: mapped }
  const why = event.response?.incomplete_details?.reason
  if (why === 'max_output_tokens') {
    yield { type: 'finish', reason: { kind: 'max-tokens' } }
    return
  }
  throw new ModelError(
    `${displayName} returned an incomplete response (${why ?? 'unknown reason'})`,
    MODEL_ERROR_CODES.SERVER,
  )
}

function* failed(event: WireStreamEvent, displayName: string): Generator<ProtocolStreamChunk> {
  // A failed generation can still be billed. Preserve the provider's
  // counters before the transport records the failure and retry admission.
  const usage = event.response?.usage ?? undefined
  const mapped = usage === undefined ? undefined : mapUsage(usage)
  if (mapped !== undefined) yield { type: 'usage', usage: mapped }
  throw failedError(event.response, displayName)
}

function* inlineError(event: WireStreamEvent, displayName: string): Generator<ProtocolStreamChunk> {
  // A top-level error event carries its fields inline rather than under a
  // `response` object, so it is reshaped to reuse the same classifier.
  const inline: WireErrorBody = {
    ...event.code === undefined ? {} : { code: event.code },
    ...event.message === undefined ? {} : { message: event.message },
  }
  throw failedError({ error: inline }, displayName)
}

function* deltaEvent(state: StreamState, event: WireStreamEvent): Generator<ProtocolStreamChunk> {
  switch (event.type) {
    case 'response.output_text.delta': yield* textDelta(state, event); return
    case 'response.reasoning_summary_text.delta': yield* summaryDelta(state, event); return
    case 'response.reasoning_text.delta': yield* reasoningDelta(state, event); return
    case 'response.function_call_arguments.delta': yield* toolDelta(state, event); return
    case 'response.image_generation_call.partial_image': yield* partialImage(state, event); return
    default: return
  }
}

function createOpenItem(
  state: StreamState, item: WireOutputItem, identity: { id: string; kind: ItemKind },
): OpenItem {
  const { id, kind } = identity
  return {
    index: state.flow.open(ItemKindCode[kind]),
    kind,
    text: new TextAccumulator(),
    args: new TextAccumulator(),
    callId: item.call_id ?? id,
    name: item.name ?? '',
    nativeName: nativeName(item.type),
    summaryIndex: undefined,
    contentIndex: undefined,
    phase: textPhase(item.phase),
  }
}
