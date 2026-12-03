import type { Message } from '../../message/index.ts'
import type { ToolCallId } from '../../primitives/index.ts'

type PairingWords = {
  words: number[]
  ids: Map<ToolCallId, number>
}

export function encodeToolPairing(messages: readonly Message[]): Uint32Array {
  const packed: PairingWords = { words: [], ids: new Map() }
  for (let row = 0; row < messages.length; row++) writeRow(packed, row, messages[row]!)
  return Uint32Array.from(packed.words)
}

function writeRow(packed: PairingWords, row: number, message: Message): void {
  const { words, ids } = packed
  const start = words.length
  const source = message.source
  const toolSource = source.kind === 'tool'
  for (let index = 0; index < message.content.length; index++) {
    const block = message.content[index]!
    if (block.type !== 'tool-call' && block.type !== 'tool-result') continue
    if (words.length === start) writeHeader(packed, row, message)
    const call = block.type === 'tool-call'
    words.push(call ? 0 : 1, handle(ids, call ? block.id : block.toolCallId), index)
  }
  if (words.length === start) {
    if (toolSource) writeHeader(packed, row, message)
    return
  }
  words[start + 3] = (words.length - start - 4) / 3
}

function writeHeader(packed: PairingWords, row: number, message: Message): void {
  const source = message.source
  const assistant = message.role === 'assistant' ? 1 : 0
  const tool = source.kind === 'tool'
  const flags = assistant | (tool ? 2 : 0)
  packed.words.push(row, flags, tool ? handle(packed.ids, source.callId) : 0, 0)
}

function handle(ids: Map<ToolCallId, number>, id: ToolCallId): number {
  const existing = ids.get(id)
  if (existing !== undefined) return existing
  const next = ids.size
  ids.set(id, next)
  return next
}
