import type { ModelFailure } from '../../../errors/index.ts'
import { Occurrences } from '../../../primitives/occurrences.ts'
import type { ContentBlock, ImageBlock, ReasoningBlock } from '../../../message/index.ts'
import { createMessage, type Message } from '../../../message/index.ts'
import type { ToolCallId } from '../../../primitives/index.ts'
import {
  CommentaryPhase, RoundPhasePolicy, planPreferredText, planRoundTextPhases,
} from '../../../stream/block-projection.ts'
import { canonicalHistoryEntries, History } from '../../history/history.ts'
import { assistantIdSnapshot } from '../../history/assistant-tool-ids.ts'
import type { HistoryEvent, SurfaceOp } from '../../history/types.ts'
import { createSpanId, type TraceRef } from '../../trace/trace.ts'
import type { AgentEvent, AgentMaintenanceEvent, AssistantContentTiming, StreamedReasoningKind } from '../types.ts'
import { type RunTurnOptions, type RoundResult } from './types.ts'
import { now } from './common.ts'

export function maintenanceEmitter(
  emit: (event: AgentEvent) => Promise<void>,
  root: TraceRef,
): (event: AgentMaintenanceEvent) => Promise<void> {
  const spans = new Map<string, TraceRef>()
  return async event => {
    if (event.type === 'compaction-start') {
      const trace: TraceRef = {
        traceId: root.traceId, spanId: createSpanId(), parentSpanId: root.spanId,
      }
      spans.set(event.compactionId, trace)
      await emit({
        type: 'span-start', trace, at: now(),
        name: `compact ${event.trigger}`, kind: 'compact',
        attributes: {
          'gen_ai.operation.name': 'compact',
          'gen_ai.compaction.id': event.compactionId,
          'gen_ai.compaction.trigger': event.trigger,
          'gen_ai.input.tokens.estimated': event.estimatedInputTokens,
        },
      })
      await emit({ ...event, trace })
      return
    }
    const trace = spans.get(event.compactionId) ?? root
    await emit({ ...event, trace })
    await emit({
      type: 'span-end', trace, at: now(), status: event.status === 'completed' ? 'success' : 'error',
      output: {
        shadowedSeqs: event.shadowedSeqs,
        estimatedTokensBefore: event.estimatedTokensBefore,
        estimatedTokensAfter: event.estimatedTokensAfter,
        ...(event.thresholdTokens === undefined ? {} : { thresholdTokens: event.thresholdTokens }),
        ...(event.estimatedNonCompactableTokens === undefined
          ? {} : { estimatedNonCompactableTokens: event.estimatedNonCompactableTokens }),
        ...(event.backoffReason === undefined ? {} : { backoffReason: event.backoffReason }),
      },
      ...(event.usage === undefined ? {} : { usage: event.usage }),
      ...(event.error === undefined ? {} : {
        error: { type: 'CompactionError', message: event.error },
      }),
    })
    spans.delete(event.compactionId)
  }
}

/** The provider's label for a reasoning block; never guessed when it gave none. */
function reasoningKindOf(block: ReasoningBlock): StreamedReasoningKind {
  return block.kind ?? 'unknown'
}

export async function emitAssistantContent(
  round: RoundResult,
  emit: (event: AgentEvent) => Promise<void>,
): Promise<void> {
  const message = round.message
  if (message === undefined) return
  const toolCallIds = Object.freeze(round.calls.map(call => call.callId))
  for (const block of message.content) {
    if (block.type === 'text' && block.text.length > 0) {
      await emit({
        type: 'assistant-text', trace: round.trace, messageId: message.id, text: block.text,
        phase: block.phase ?? (round.calls.length > 0 ? 'commentary' : 'final-answer'),
        timing: round.timing, toolCallIds, afterToolCallIds: round.afterToolCallIds,
      })
    } else if (block.type === 'reasoning' && block.text.length > 0) {
      await emit({
        type: 'assistant-reasoning', trace: round.trace, messageId: message.id, text: block.text,
        reasoningKind: reasoningKindOf(block),
        timing: round.timing, toolCallIds, afterToolCallIds: round.afterToolCallIds,
      })
    } else if (block.type === 'native-tool-call') {
      await emit({ type: 'assistant-native-tool', trace: round.trace, messageId: message.id, call: block })
    }
  }
}

export function classifyTextPhases(
  blocks: readonly ContentBlock[],
  processOnly = false,
  hasHostCalls = blocks.some(block => block.type === 'tool-call'),
): ContentBlock[] {
  const lastNative = blocks.findLastIndex(block => block.type === 'native-tool-call')
  const policy = processOnly || hasHostCalls ? RoundPhasePolicy.allCommentary : RoundPhasePolicy.default
  const phases = planRoundTextPhases(blocks.length, lastNative, policy)
  return blocks.map((block, index) => {
    if (block.type !== 'text') return block
    // The host's dedicated process phase is authoritative even when the
    // provider calls this individual generation a final answer.
    if (!processOnly && block.phase !== undefined) return block
    const commentary = phases === undefined
      ? processOnly || hasHostCalls || index < lastNative : phases[index] === CommentaryPhase
    return { ...block, phase: commentary ? 'commentary' as const : 'final-answer' as const }
  })
}

export function invalidHostToolCall(
  blocks: readonly ContentBlock[],
  _history: History,
): ModelFailure | undefined {
  for (const block of blocks) {
    if (block.type !== 'tool-call') continue
    if (typeof block.id !== 'string' || block.id.trim().length === 0
      || typeof block.name !== 'string' || block.name.trim().length === 0
      || typeof block.arguments !== 'string') {
      return {
        message: 'provider emitted a host tool call with invalid identity, name, or arguments',
        code: 'INVALID_TOOL_CALL',
      }
    }
  }
  return undefined
}

/**
 * Drop a repeated tool-call id instead of failing the round over it.
 *
 * Results are paired to calls by id, so two calls sharing one id cannot both be
 * answered — but the FIRST of them is perfectly good work, and killing the turn
 * throws it away along with everything the model had done to get there. Codex
 * treats a duplicate as something to reconcile rather than to abort on. The
 * repeat is removed, the original stands, and the model is told which id it
 * reused so its next round does not repeat the mistake.
 * @param blocks - The assistant content as the provider sent it.
 * @param history - The turn so far; ids already used are duplicates too.
 * @returns The content to keep, and the ids that were dropped.
 */
export function dropDuplicateToolCalls(
  blocks: readonly ContentBlock[],
  history: History,
): { readonly blocks: readonly ContentBlock[]; readonly dropped: readonly string[] } {
  const entries = history.entries
  const indexed = entries === canonicalHistoryEntries ? assistantIdSnapshot(history) : undefined
  const seen = new Occurrences()
  const dropped: string[] = []
  let kept: ContentBlock[]
  try {
    if (indexed === undefined) seedAssistantIds(seen, Reflect.apply(entries, history, []))
    kept = blocks.filter((block) => {
      if (block.type !== 'tool-call' || typeof block.id !== 'string') return true
      const id = block.id
      if (seen.has(id) || indexed?.(id) === true) {
        dropped.push(block.id)
        return false
      }
      seen.add(block.id)
      return true
    })
  } finally {
    seen.release()
  }
  return dropped.length === 0 ? { blocks, dropped } : { blocks: kept, dropped }
}

function seedAssistantIds(seen: Occurrences, entries: ReturnType<History['entries']>): void {
  for (const entry of entries) {
    if (entry.event.kind !== 'assistant') continue
    for (const block of entry.event.message.content) {
      if (block.type === 'tool-call') seen.add(block.id)
    }
  }
}

export function contentTiming(hasToolCalls: boolean, followsToolResults: boolean): AssistantContentTiming {
  if (hasToolCalls && followsToolResults) return 'between-tools'
  if (hasToolCalls) return 'before-tools'
  if (followsToolResults) return 'after-tools'
  return 'standalone'
}

export function recentToolResultIds(history: History): readonly ToolCallId[] {
  const ids: ToolCallId[] = []
  const entries = history.entries()
  for (let index = entries.length - 1; index >= 0; index--) {
    const event = entries[index]?.event
    if (event === undefined) continue
    if (event.kind === 'assistant' || (event.kind === 'user' && event.message.source.kind === 'user')) break
    if (event.kind === 'tool-result') ids.unshift(event.callId)
  }
  return Object.freeze(ids)
}

export function systemText(options: RunTurnOptions, forcedFinal: boolean): string {
  const parts = [options.system]
  if (options.commentary === 'concise') {
    parts.push(
      'Before calling tools, give a brief user-visible progress update about what you are ' +
      'about to do. After tool results, briefly summarize what changed before another ' +
      'action. Do not reveal private chain-of-thought; communicate only intent and observed ' +
      'outcomes.',
    )
  } else if (options.commentary === 'off') {
    parts.push(
      'Do not emit progress commentary around tool calls; call tools directly and provide ' +
      'only the final answer.')
  }
  if (forcedFinal) parts.push(
    'Tool use is now disabled. Write the final report from the information already ' +
    'gathered: findings or changes, supporting evidence and verification, and what ' +
    'remains unknown or unfinished. Reconcile any task list in the report without ' +
    'claiming unfinished items are done. Do not call a submission or planning tool; this ' +
    'report is the final response.',
  )
  return parts.filter((part): part is string => part !== undefined && part.length > 0).join('\n\n')
}

export function createAssistant(options: RunTurnOptions, content: readonly ContentBlock[],
  replayState: unknown): Message {
  const source = {
    kind: 'model' as const, provider: options.config.provider, model: options.config.model,
    ...replayState === undefined ? {} : { replayState },
  }
  return createMessage({ role: 'assistant', content, source })
}

/** Whether a reply shows the user an image it produced, directly or as a provider tool's result. */
export function hasImageOutput(blocks: readonly ContentBlock[]): boolean {
  return blocks.some(block => block.type === 'image'
    || (block.type === 'native-tool-call' && block.content.some(content => content.type === 'image')))
}

type AssistantEntry = Extract<HistoryEvent, { kind: 'assistant' }>

const isInlineImage = (block: ContentBlock | ImageBlock) => block.type === 'image' && block.source.kind === 'base64'

/** Leaves one block's image bytes out; `omitted` counts what was left out. */
function withoutImageBytes(block: ContentBlock, omitted: { count: number }): ContentBlock {
  if (block.type === 'image' && isInlineImage(block)) {
    omitted.count++
    // Kept as narration, so the reply is never empty and a replay still tells
    // the model an image stood here; `textOf` does not read commentary.
    return { type: 'text', phase: 'commentary',
      text: '[A generated image was here; it is not kept in the conversation history.]' }
  }
  if (block.type !== 'native-tool-call' || !block.content.some(isInlineImage)) return block
  omitted.count += block.content.filter(isInlineImage).length
  return { ...block, content: block.content.filter(content => !isInlineImage(content)) }
}

/**
 * Records an assistant reply in the history.
 *
 * Generated images are the one part of a reply that can outgrow a history
 * entry: each is megabytes of base64, and a reply may hold several, as image
 * blocks or inside provider image calls. When the reply does not fit, the
 * history keeps it without those bytes, and says how many it left out, rather
 * than failing the turn after the images were paid for. The host has them
 * already, on the `assistant-message` event, and stores them where it stores
 * files; replay sends an image call without its result, as it does for a
 * history the host saved without images.
 */
export function recordAssistant(history: History, entry: AssistantEntry, surfaceOp?: SurfaceOp): void {
  try {
    history.append(entry, surfaceOp)
  } catch (error: unknown) {
    const omitted = { count: 0 }
    const content = entry.message.content.map(block => withoutImageBytes(block, omitted))
    if (!(error instanceof RangeError) || omitted.count === 0) throw error
    history.append({ ...entry, message: { ...entry.message, content },
      omittedImages: (entry.omittedImages ?? 0) + omitted.count }, surfaceOp)
  }
}

/** The turn's latest reply is an image with no text: an answer, not a silence. */
export function answeredWithImage(history: Pick<History, 'entries'>): boolean {
  const entries = history.entries()
  const assistant = entries.findLast(entry => entry.event.kind === 'assistant')
  const user = entries.findLast(entry => entry.event.kind === 'user' && entry.event.message.source.kind === 'user')
  return assistant?.event.kind === 'assistant' && (user === undefined || assistant.seq > user.seq)
    && (hasImageOutput(assistant.event.message.content) || (assistant.event.omittedImages ?? 0) > 0)
}

export function textOf(blocks: readonly ContentBlock[]): string {
  const text = blocks.filter((block): block is Extract<ContentBlock, { type: 'text' }> => block.type === 'text')
  const isFinal = (block: Extract<ContentBlock, { type: 'text' }>) => block.phase === 'final-answer'
  const selected = planPreferredText(text, isFinal)
  const final = selected === undefined ? text.filter(isFinal) : text.filter((_, index) => selected[index] === 1)
  if (final.length > 0) return final.map(block => block.text).join('')
  return text.filter(block => block.phase !== 'commentary').map(block => block.text).join('')
}
