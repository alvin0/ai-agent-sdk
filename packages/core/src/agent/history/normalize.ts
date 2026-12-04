import type { ContentBlock, ToolCallBlock } from '../../message/index.ts'
import { freezeMessage, type Message } from '../../message/index.ts'
import { MessageId, type ToolCallId } from '../../primitives/index.ts'
import { utf16StringFromWords } from '../../primitives/utf16.ts'
import { getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'
import { isStoredHistoryMessages } from './project.ts'
import { encodeToolPairing } from './normalize-metadata.ts'

/** Repair provider-invalid tool pairing without mutating persisted history. */
export function normalizeToolPairing(messages: readonly Message[]): readonly Message[] {
  const runtime = getRustRuntime()
  if (runtime !== undefined && isStoredHistoryMessages(messages)) return normalizeStored(messages, runtime)
  return normalizeCompatible(messages)
}

const SKIP_ROW = 0xffff_ffff

function normalizeStored(messages: readonly Message[], runtime: RustRuntime): readonly Message[] {
  const metadata = encodeToolPairing(messages)
  if (metadata.length === 0) return Object.freeze([...messages])
  const plan = planToolPairing(runtime, metadata)
  if (plan.length === 0) return Object.freeze([...messages])
  return applyToolPairing(messages, plan)
}

function planToolPairing(runtime: RustRuntime, words: readonly number[]): Uint32Array {
  if (runtime.planHistoryToolPairingText === undefined || words.some(word => word > 0xffff)) {
    return runtime.planHistoryToolPairing(Uint32Array.from(words))
  }
  return runtime.planHistoryToolPairingText(utf16StringFromWords(words))
}

function applyToolPairing(messages: readonly Message[], plan: Uint32Array): readonly Message[] {
  const result: Message[] = []
  let cursor = 0
  for (let row = 0; row < messages.length; row++) {
    if (plan[cursor] === row && plan[cursor + 1] === SKIP_ROW) {
      cursor += 2
      continue
    }
    const message = messages[row]!
    result.push(message)
    while (plan[cursor] === row) {
      const call = message.content[plan[cursor + 1]!] as ToolCallBlock
      result.push(syntheticInterruptedResult(message, call.id))
      cursor += 2
    }
  }
  return Object.freeze(result)
}

function normalizeCompatible(messages: readonly Message[]): readonly Message[] {
  const answered = answeredToolCalls(messages)

  const result: Message[] = []
  const seenCalls = new Set<ToolCallId>()
  for (const message of messages) {
    if (message.source.kind === 'tool' && !seenCalls.has(message.source.callId)) continue
    result.push(message)
    if (message.role !== 'assistant') continue
    appendInterruptedCalls(message, answered, seenCalls, result)
  }
  return Object.freeze(result)
}

function answeredToolCalls(messages: readonly Message[]): ReadonlySet<ToolCallId> {
  const calls = new Set<ToolCallId>()
  const answered = new Set<ToolCallId>()
  for (const message of messages) {
    for (const block of message.content) {
      if (block.type === 'tool-call') calls.add(block.id)
      if (block.type === 'tool-result' && calls.has(block.toolCallId)) answered.add(block.toolCallId)
    }
  }

  return answered
}

function appendInterruptedCalls(
  message: Message, answered: ReadonlySet<ToolCallId>, seenCalls: Set<ToolCallId>, result: Message[],
): void {
  for (const block of message.content) {
    if (block.type !== 'tool-call') continue
    seenCalls.add(block.id)
    if (!answered.has(block.id)) result.push(syntheticInterruptedResult(message, block.id))
  }
}

function syntheticInterruptedResult(owner: Message, callId: ToolCallId): Message {
  const content: ContentBlock[] = [{
    type: 'tool-result',
    toolCallId: callId,
    content: [{ type: 'text', text: 'Error: the previous tool call was interrupted before a result was recorded' }],
    isError: true,
  }]
  return freezeMessage({
    id: MessageId(`synthetic-tool-result:${owner.id}:${callId}`),
    role: 'user',
    source: { kind: 'tool', callId },
    content,
  })
}
