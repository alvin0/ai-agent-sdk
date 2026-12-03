import type { ContentBlock, ImageBlock, Message, TextBlock } from '@alvin0/ai-agent-sdk-core'
import { chatFlush, chatMessagePlan, chatPart } from './chat-policy.ts'
import { replayField, type ReplayContext, type ReplayedReasoning } from './reasoning.ts'
import type { WireContentPart, WireImageDetail, WireMessage, WireToolCall } from './wire.ts'

/** Separator used whenever several text blocks collapse into one string. */
const TEXT_JOINER = '\n'

function textBlocks(blocks: readonly ContentBlock[]): TextBlock[] {
  return blocks.filter((block): block is TextBlock => block.type === 'text')
}

export function joinedText(blocks: readonly ContentBlock[]): string {
  return textBlocks(blocks).map(block => block.text).join(TEXT_JOINER)
}

/** `original` has no wire spelling here, so it travels as no detail at all. */
function imageDetail(block: ImageBlock): WireImageDetail | undefined {
  const detail = block.detail
  if (detail === 'auto' || detail === 'low' || detail === 'high') return detail
  return undefined
}

/**
 * Convert one image block to an `image_url` part.
 *
 * A provider-side uploaded file has no representation in this API — the part
 * only accepts a URL — so a `file` source yields nothing rather than a
 * fabricated URL that would 400 at best and fetch the wrong bytes at worst.
 */
function imagePart(block: ImageBlock): WireContentPart | undefined {
  if (block.source.kind === 'file') return undefined
  const url = block.source.kind === 'url'
    ? block.source.url
    : `data:${block.source.mediaType};base64,${block.source.data}`
  const detail = imageDetail(block)
  return { type: 'image_url', image_url: { url, ...detail === undefined ? {} : { detail } } }
}

function contentPart(block: ContentBlock): WireContentPart | undefined {
  if (block.type === 'text') return { type: 'text', text: block.text }
  if (block.type === 'image') return imagePart(block)
  // `document` included: Chat Completions has no document part, and rendering a
  // PDF as text here would drop the page images the caller asked the model to read.
  return undefined
}

function toolCall(block: Extract<ContentBlock, { type: 'tool-call' }>): WireToolCall {
  return {
    id: block.id,
    type: 'function',
    function: {
      name: block.name,
      // VERBATIM. The string is replayed exactly as the model produced it: a
      // `JSON.parse`/`JSON.stringify` round-trip reorders keys and renormalizes
      // numbers, and some models read that exact string as their own context.
      // Only a truly empty value is substituted, because `arguments` must still
      // be valid JSON.
      arguments: block.arguments.length > 0 ? block.arguments : '{}',
    },
  }
}

interface MessageGroup {
  readonly parts: WireContentPart[]
  readonly calls: WireToolCall[]
  readonly reasoning: ReplayedReasoning | undefined
}

type MessageItem = MessageGroup | { readonly result: WireMessage }

/** Expand one message, preserving the top-level positions of all tool results. */
export function appendMessage(
  message: Message,
  messages: WireMessage[],
  replay: ReplayContext | undefined,
): void {
  const assistant = message.role === 'assistant'
  const items: MessageItem[] = []
  let parts: WireContentPart[] = []
  let calls: WireToolCall[] = []
  let reasoning: ReplayedReasoning | undefined

  const flush = (): void => {
    if (parts.length === 0 && calls.length === 0) return
    const group = { parts, calls, reasoning }
    if (hasCoercion(group)) {
      flushMessageItems(items, assistant, messages)
      appendGroup(group, chatMessagePlan(Uint8Array.from(groupKinds(group)), assistant).at(-1)!, messages)
    } else {
      items.push(group)
    }
    parts = []
    calls = []
    reasoning = undefined
  }

  for (const block of message.content) {
    switch (block.type) {
      case 'text':
      case 'image':
      case 'document': {
        const part = contentPart(block)
        if (part !== undefined) parts.push(part)
        break
      }
      case 'tool-call': calls.push(toolCall(block)); break
      case 'tool-result': {
        flush()
        items.push({ result: { role: 'tool', tool_call_id: block.toolCallId, content: joinedText(block.content) } })
        break
      }
      case 'reasoning': reasoning = collectReasoning(reasoning, block, replay); break
      default: break
    }
  }
  flush()
  flushMessageItems(items, assistant, messages)
}

/** JS join may coerce a dynamically supplied payload before a later getter is called. */
function hasCoercion(group: MessageGroup): boolean {
  return group.parts.some(part => part.type === 'text' && typeof part.text !== 'string')
    || group.reasoning?.texts.some(text => typeof text !== 'string') === true
}

function* groupKinds(group: MessageGroup): Generator<number> {
  for (const part of group.parts) yield part.type === 'text' ? chatPart.text : chatPart.image
  if (group.calls.length > 0) yield chatPart.call
}

function flushMessageItems(items: MessageItem[], assistant: boolean, messages: WireMessage[]): void {
  if (items.length === 0) return
  const groups: { readonly item: MessageItem; readonly offset: number }[] = []
  const kinds: number[] = []
  for (const item of items) {
    if (!('result' in item)) {
      for (const kind of groupKinds(item)) kinds.push(kind)
    }
    groups.push({ item, offset: kinds.length })
    kinds.push(chatPart.result)
  }
  const plan = chatMessagePlan(Uint8Array.from(kinds), assistant)
  for (const { item, offset } of groups) {
    if ('result' in item) messages.push(item.result)
    else appendGroup(item, plan[offset]!, messages)
  }
  items.length = 0
}

function appendGroup(group: MessageGroup, action: number, messages: WireMessage[]): void {
  const message = messageGroup(action, group.parts, group.calls, group.reasoning)
  if (message !== undefined) messages.push(message)
}

function messageGroup(
  action: number, parts: WireContentPart[], calls: WireToolCall[], reasoning: ReplayedReasoning | undefined,
): WireMessage | undefined {
  switch (action) {
    case chatFlush.assistant: return assistantMessage(parts, calls, reasoning)
    case chatFlush.userText: return { role: 'user', content: joinedParts(parts) }
    case chatFlush.userParts: return { role: 'user', content: parts }
    default: return undefined
  }
}

function joinedParts(parts: readonly WireContentPart[]): string {
  return parts.flatMap(part => part.type === 'text' ? [part.text] : []).join(TEXT_JOINER)
}

function assistantMessage(
  parts: readonly WireContentPart[],
  calls: WireToolCall[],
  reasoning: ReplayedReasoning | undefined,
): WireMessage {
  const spoken = joinedParts(parts)
  const thought = reasoning?.texts.join(TEXT_JOINER)
  // Tag-borne reasoning goes back exactly where the model wrote it.
  const text = reasoning?.field === 'think-tag' ? `<think>${thought ?? ''}</think>\n\n${spoken}` : spoken
  return {
    role: 'assistant',
    ...reasoning === undefined || reasoning.field === 'think-tag' ? {} : { [reasoning.field]: thought },
    // Absent on a turn that only called tools; an empty string there reads
    // to the model as "I said nothing out loud", which is a different claim.
    ...text.length === 0 ? {} : { content: text },
    ...calls.length === 0 ? {} : { tool_calls: calls },
  }
}

/** Fold one reasoning block into what the next assistant wire message replays. */
function collectReasoning(
  pending: ReplayedReasoning | undefined,
  block: Extract<ContentBlock, { type: 'reasoning' }>,
  replay: ReplayContext | undefined,
): ReplayedReasoning | undefined {
  const field = replay === undefined ? undefined : replayField(block, replay)
  if (field === undefined || block.text.length === 0) return pending
  return { field: pending?.field ?? field, texts: [...pending?.texts ?? [], block.text] }
}

