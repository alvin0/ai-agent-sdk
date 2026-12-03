import { ToolCallId, type TextAccumulator } from '@alvin0/ai-agent-sdk-core'
import { isJsonValue } from '@alvin0/ai-agent-sdk-core'
import type {
  AssistantTextPhase, ContentBlock, ImageMediaType, ReasoningKind, TextAnnotation,
} from '@alvin0/ai-agent-sdk-core'
import type { ProtocolRequest } from './contract.ts'
import type { ResponsesReasoningState } from './serialize.ts'
import type { WireOutputItem } from './wire.ts'
import type { ResponsesStreamState } from './internal/response-wire-contract.ts'
import { ReasoningPart, ReasoningSource } from './responses-state.ts'

export type ItemKind = 'text' | 'reasoning' | 'tool-call' | 'native-tool-call'

export interface OpenItem {
  readonly index: number
  readonly kind: ItemKind
  text: TextAccumulator
  args: TextAccumulator
  callId: string
  name: string
  nativeName: string
  /** Last `summary_index` seen, so a new paragraph gets a separator. */
  summaryIndex: number | undefined
  /** Last reasoning `content_index` seen, joined the same way as the done item's parts. */
  contentIndex: number | undefined
  phase: AssistantTextPhase | undefined
}

export function textPhase(value: string | undefined): AssistantTextPhase | undefined {
  if (value === 'commentary') return 'commentary'
  if (value === 'final_answer') return 'final-answer'
  return undefined
}

export function itemKind(type: string | undefined): ItemKind | undefined {
  switch (type) {
    case 'message': return 'text'
    case 'reasoning': return 'reasoning'
    case 'function_call': return 'tool-call'
    case 'web_search_call': return 'native-tool-call'
    case 'image_generation_call': return 'native-tool-call'
    default: return undefined
  }
}

export function nativeName(type: string | undefined): string {
  if (type === 'web_search_call') return 'web-search'
  if (type === 'image_generation_call') return 'image-generation'
  return type?.replace(/_call$/, '').replaceAll('_', '-') ?? 'native-tool'
}

export function textAnnotations(item: WireOutputItem): TextAnnotation[] {
  if (!Array.isArray(item.content)) return []
  return item.content.flatMap((part) => {
    if (typeof part !== 'object' || part === null) return []
    const annotations = (part as Record<string, unknown>).annotations
    if (!Array.isArray(annotations)) return []
    return annotations.flatMap((annotation): TextAnnotation[] => {
      if (typeof annotation !== 'object' || annotation === null) return []
      const record = annotation as Record<string, unknown>
      if (record.type !== 'url_citation' || typeof record.url !== 'string') return []
      return [{
        type: 'url-citation',
        url: record.url,
        ...typeof record.title === 'string' ? { title: record.title } : {},
        ...typeof record.start_index === 'number' ? { startIndex: record.start_index } : {},
        ...typeof record.end_index === 'number' ? { endIndex: record.end_index } : {},
      }]
    })
  })
}

export function itemText(item: WireOutputItem): string {
  const content = item.content
  if (!Array.isArray(content)) return ''
  return content
    .map((part) => {
      if (typeof part !== 'object' || part === null) return ''
      const record = part as Record<string, unknown>
      return typeof record.text === 'string' ? record.text : ''
    })
    .join('')
}

export function itemSummary(item: WireOutputItem): string[] {
  const summary = item.summary
  if (!Array.isArray(summary)) return []
  return summary
    .map((part) => {
      if (typeof part !== 'object' || part === null) return ''
      const record = part as Record<string, unknown>
      return typeof record.text === 'string' ? record.text : ''
    })
    .filter(text => text.length > 0)
}

export function doneBlock(
  item: WireOutputItem, open: OpenItem, imageMediaType: ImageMediaType, flow: ResponsesStreamState,
): ContentBlock | undefined {
  switch (open.kind) {
    case 'text': return doneText(item, open)
    case 'reasoning': return doneReasoning(item, open, flow)
    case 'tool-call': return doneTool(item, open)
    case 'native-tool-call': return doneNative(item, open, imageMediaType)
    default: return undefined
  }
}

function doneText(item: WireOutputItem, open: OpenItem): ContentBlock {
  const text = itemText(item)
  const phase = textPhase(item.phase) ?? open.phase
  return {
    type: 'text',
    text: text.length > 0 ? text : open.text.text,
    ...phase === undefined ? {} : { phase },
    ...textAnnotations(item).length === 0 ? {} : { annotations: textAnnotations(item) },
  }
}

function doneReasoning(item: WireOutputItem, open: OpenItem, flow: ResponsesStreamState): ContentBlock {
  const summary = itemSummary(item)
  const content = itemReasoningContent(item)
  const state: ResponsesReasoningState = {
    ...typeof item.id === 'string' ? { id: item.id } : {},
    ...typeof item.encrypted_content === 'string'
      ? { encryptedContent: item.encrypted_content }
      : {},
    ...summary.length > 0 ? { summary } : {},
    ...content.length > 0 ? { content } : {},
  }
  const flags = (summary.length > 0 ? 1 : 0) | (open.text.length > 0 ? 2 : 0) | (content.length > 0 ? 4 : 0)
  const plan = flow.reasoningDone(open.index, flags)
  const kind = reasoningLabel(plan >> 2)
  return {
    type: 'reasoning',
    text: reasoningTextOf(plan & 3, open, summary, content),
    ...kind === undefined ? {} : { kind },
    providerState: state,
  }
}

function reasoningLabel(label: number): ReasoningKind | undefined {
  if (label === ReasoningPart.Summary) return 'summary'
  if (label === ReasoningPart.Content) return 'content'
  return undefined
}

/** A server that skips the delta events still puts the thoughts on the done item. */
function reasoningTextOf(
  source: number, open: OpenItem, summary: readonly string[], content: readonly string[],
): string {
  if (source === ReasoningSource.Summary) return summary.join('\n\n')
  if (source === ReasoningSource.Deltas) return open.text.text
  return content.join('\n\n')
}

/** `reasoning_text` parts of a done reasoning item, in order. */
export function itemReasoningContent(item: WireOutputItem): string[] {
  const content = item.content
  if (!Array.isArray(content)) return []
  return content.flatMap((part) => {
    if (typeof part !== 'object' || part === null) return []
    const record = part as Record<string, unknown>
    return record.type === 'reasoning_text' && typeof record.text === 'string' && record.text.length > 0
      ? [record.text]
      : []
  })
}

function doneTool(item: WireOutputItem, open: OpenItem): ContentBlock {
  const args = typeof item.arguments === 'string' && item.arguments.length > 0
    ? item.arguments
    : open.args.text
  return {
    type: 'tool-call',
    id: ToolCallId(item.call_id ?? open.callId),
    name: item.name ?? open.name,
    arguments: args.length > 0 ? args : '{}',
  }
}

function doneNative(item: WireOutputItem, open: OpenItem, imageMediaType: ImageMediaType): ContentBlock {
  const content: ContentBlock[] = open.nativeName === 'image-generation'
    && typeof item.result === 'string' && item.result.length > 0
    ? [{
      type: 'image',
      source: { kind: 'base64', mediaType: imageMediaType, data: item.result },
    }]
    : []
  return {
    type: 'native-tool-call',
    id: item.id ?? open.callId,
    name: open.nativeName,
    ...typeof item.status === 'string' ? { status: item.status } : {},
    ...isJsonValue(item.action) ? { arguments: item.action } : {},
    content,
    // The image is kept once, as public content; replay reads it back from there.
    providerState: content.length > 0 ? withoutResult(item) : item,
  }
}

function withoutResult(item: WireOutputItem): WireOutputItem {
  const { result: _result, ...rest } = item
  return rest
}


export function kindToBlockType(kind: ItemKind): 'text' | 'reasoning' | 'tool-call' | 'native-tool-call' {
  return kind
}

export function requestedImageMediaType(request: ProtocolRequest | undefined): ImageMediaType {
  const tool = request?.options.tools?.find(candidate => 'type' in candidate
    && candidate.type === 'native'
    && candidate.name === 'image-generation')
  if (tool === undefined || !('format' in tool)) return 'image/png'
  if (tool.format === 'jpeg') return 'image/jpeg'
  if (tool.format === 'webp') return 'image/webp'
  return 'image/png'
}
