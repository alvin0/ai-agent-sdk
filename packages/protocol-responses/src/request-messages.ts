import type { ContentBlock, TextBlock } from '@alvin0/ai-agent-sdk-core'
import type { Message } from '@alvin0/ai-agent-sdk-core'
import type { WireContentPart, WireInputItem } from './wire.ts'
import type { ResponsesReasoningState } from './serialize-types.ts'
import { contentPart, reasoningStateOf, toolResultOutput, nativeReplayItem } from './request-content.ts'
import { ReplaySource, replayContentSource, replaySummarySource } from './replay-policy.ts'
import { getWireRuntime } from './internal/rust-runtime.ts'

type Boundary = { readonly phase: TextBlock['phase']; item: WireInputItem | undefined }
type MessageRecord = { readonly part: WireContentPart } | Boundary

interface MessageCapture {
  readonly role: 'user' | 'assistant'
  readonly records: MessageRecord[]
  phase: TextBlock['phase']
  hasParts: boolean
}

/** Flush content at standalone-item boundaries to preserve conversation order. */
export function appendMessage(message: Message, items: WireInputItem[], dialectMessagePhase: boolean): void {
  const capture: MessageCapture = {
    role: message.role === 'assistant' ? 'assistant' : 'user', records: [], phase: undefined, hasParts: false,
  }
  for (const block of message.content) {
    if (block.type === 'text' || block.type === 'image' || block.type === 'document') appendContent(block, capture)
    else appendControl(block, capture)
  }
  recordBoundary(capture)
  materialize(capture, items, dialectMessagePhase)
}

function recordBoundary(capture: MessageCapture): Boundary {
  const boundary: Boundary = { phase: capture.phase, item: undefined }
  capture.records.push(boundary)
  // Keep the original phase-reset timing even when a subsequent phase getter has side effects.
  if (capture.hasParts) capture.phase = undefined
  capture.hasParts = false
  return boundary
}

function materialize(capture: MessageCapture, items: WireInputItem[], dialectMessagePhase: boolean): void {
  const { records, role } = capture
  const runtime = getWireRuntime()
  const plan = runtime?.responsesRequestPlan(Uint8Array.from(records, record => 'part' in record ? 1 : 2))
  let parts: WireContentPart[] = []
  for (const [index, record] of records.entries()) {
    if ('part' in record) {
      parts.push(record.part)
      continue
    }
    if (plan === undefined ? parts.length > 0 : plan[index] === 1) {
      items.push(contentItem(role, parts, record.phase, dialectMessagePhase))
      parts = []
    }
    if (record.item !== undefined) items.push(record.item)
  }
}

function contentItem(
  role: 'user' | 'assistant', parts: WireContentPart[], phase: TextBlock['phase'], dialectMessagePhase: boolean,
): WireInputItem {
  return {
    type: 'message', role, content: parts,
    ...role === 'assistant' && dialectMessagePhase && phase !== undefined
      ? { phase: phase === 'final-answer' ? 'final_answer' as const : phase } : {},
  }
}

function appendContent(block: ContentBlock, capture: MessageCapture): void {
  if (block.type === 'text' && block.phase !== undefined && capture.phase !== undefined
    && capture.phase !== block.phase) {
    recordBoundary(capture)
  }
  if (block.type === 'text' && block.phase !== undefined) capture.phase = block.phase
  const part = contentPart(block, capture.role)
  if (part !== undefined) {
    capture.records.push({ part })
    capture.hasParts = true
  }
}

function appendControl(block: ContentBlock, capture: MessageCapture): void {
  switch (block.type) {
    case 'reasoning':
      recordBoundary(capture).item = reasoningItem(block)
      return
    case 'tool-call':
      recordBoundary(capture).item = { type: 'function_call', call_id: block.id, name: block.name,
        arguments: block.arguments.length > 0 ? block.arguments : '{}' }
      return
    case 'tool-result':
      recordBoundary(capture).item = { type: 'function_call_output', call_id: block.toolCallId,
        output: toolResultOutput(block.content) }
      return
    case 'native-tool-call':
      recordBoundary(capture).item = nativeReplayItem(block)
      return
    default: return
  }
}

function reasoningItem(block: Extract<ContentBlock, { type: 'reasoning' }>): WireInputItem | undefined {
  const state = reasoningStateOf(block.providerState)
  const content = reasoningContent(state, block)
  // Unfinished reasoning has no replay identity and cannot be sent back.
  if (state.id === undefined && state.encryptedContent === undefined) return undefined
  const summary = reasoningSummary(state, block, content)
  return {
    type: 'reasoning',
    ...state.id === undefined ? {} : { id: state.id },
    summary: summary.map(text => ({ type: 'summary_text' as const, text })),
    ...content === undefined
      ? {}
      : { content: content.map(text => ({ type: 'reasoning_text' as const, text })) },
    ...state.encryptedContent === undefined ? {} : { encrypted_content: state.encryptedContent },
  }
}

/**
 * Raw reasoning to replay as `reasoning_text`, never relabelled as a summary.
 *
 * A block read before raw content was tracked still says `kind: 'content'`,
 * which is enough to put its text back where it came from.
 */
function reasoningContent(
  state: ResponsesReasoningState,
  block: Extract<ContentBlock, { type: 'reasoning' }>,
): readonly string[] | undefined {
  // Raw content needs the item id it belongs to; without one it is not a replay.
  const source = replayContentSource(state)
  if (source === ReplaySource.Stored) return state.content
  if (source !== ReplaySource.Block || block.kind !== 'content' || block.text.length === 0) return undefined
  return [block.text]
}

function reasoningSummary(
  state: ResponsesReasoningState,
  block: Extract<ContentBlock, { type: 'reasoning' }>,
  content: readonly string[] | undefined,
): readonly string[] {
  const source = replaySummarySource(state, content !== undefined)
  if (source === ReplaySource.Stored && state.summary !== undefined) return state.summary
  // Raw content — tracked, or only known from `reasoning_text` deltas — is never
  // relabelled as a summary, even when it cannot be replayed.
  if (source !== ReplaySource.Block || block.kind === 'content') return []
  return block.text.length > 0 ? [block.text] : []
}
