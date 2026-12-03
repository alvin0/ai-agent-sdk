import {
  TextAccumulator,
  ToolCallId,
  type ContentBlock,
  type TextAnnotation,
} from '@alvin0/ai-agent-sdk-core'
import type { ProtocolStreamChunk  } from './contract.ts'
import type {
  GeminiThoughtState,
  WireAnnotation,
  WireContent,
  WireStepData,
  WireStreamEvent,
} from './wire.ts'
import { DELTA, deltaAction, stepKind, type StepKind } from './wire-actions.ts'

export interface OpenStep {
  readonly index: number
  readonly kind: StepKind
  text: TextAccumulator
  arguments: TextAccumulator
  readonly initialArguments: unknown
  callId: string
  name: string
  signature: string | undefined
  summary: WireContent[]
  annotations: TextAnnotation[]
}

function contentList(value: unknown): WireContent[] {
  if (!Array.isArray(value)) return []
  return value.filter((item): item is WireContent => typeof item === 'object' && item !== null
    && ((item as { type?: unknown }).type === 'text' || (item as { type?: unknown }).type === 'image'))
}

function textOf(contents: readonly WireContent[]): string {
  return contents.filter((item): item is Extract<WireContent, { type: 'text' }> => item.type === 'text')
    .map(item => item.text)
    .join('')
}

function annotationsOf(value: unknown): TextAnnotation[] {
  if (!Array.isArray(value)) return []
  return value.flatMap((item): TextAnnotation[] => {
    if (typeof item !== 'object' || item === null) return []
    const annotation = item as WireAnnotation
    if (annotation.type !== 'url_citation' || typeof annotation.url !== 'string') return []
    return [{
      type: 'url-citation',
      url: annotation.url,
      ...(typeof annotation.title === 'string' ? { title: annotation.title } : {}),
      ...(typeof annotation.start_index === 'number' ? { startIndex: annotation.start_index } : {}),
      ...(typeof annotation.end_index === 'number' ? { endIndex: annotation.end_index } : {}),
      providerState: structuredClone(annotation),
    }]
  })
}

function contentAnnotations(contents: readonly WireContent[]): TextAnnotation[] {
  return contents.flatMap(item => item.type === 'text' ? annotationsOf(item.annotations) : [])
}

export function createOpenStep(step: WireStepData, index: number): OpenStep | undefined {
  const kind = stepKind(step.type)
  if (kind === undefined) return undefined
  const content = contentList(step.content)
  const summary = contentList(step.summary)
  return {
    index,
    kind,
    text: new TextAccumulator(initialStepText(kind, content, summary)),
    arguments: new TextAccumulator(),
    initialArguments: step.arguments,
    callId: step.id ?? `call-${index}`,
    name: step.name ?? '',
    signature: step.signature,
    summary,
    annotations: contentAnnotations(content),
  }
}

export function blockOf(step: OpenStep): ContentBlock {
  if (step.kind === 'text') {
    return {
      type: 'text', text: step.text.text,
      ...(step.annotations.length === 0 ? {} : { annotations: step.annotations }),
    }
  }
  if (step.kind === 'reasoning') {
    const state: GeminiThoughtState = {
      ...(step.signature === undefined ? {} : { signature: step.signature }),
      ...(step.summary.length === 0 ? {} : { summary: step.summary }),
    }
    // The API returns thought summaries, never the thoughts themselves.
    return { type: 'reasoning', text: step.text.text, kind: 'summary', providerState: state }
  }
  const argumentsText = step.arguments.length > 0
    ? step.arguments.text
    : jsonArguments(step.initialArguments)
  return {
    type: 'tool-call', id: ToolCallId(step.callId), name: step.name,
    arguments: argumentsText,
  }
}

function jsonArguments(value: unknown): string {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return '{}'
  return JSON.stringify(value)
}

function thoughtSummaryContent(value: unknown): WireContent[] {
  if (Array.isArray(value)) return contentList(value)
  if (typeof value === 'object' && value !== null) return contentList([value])
  return []
}

function initialStepText(kind: StepKind, content: WireContent[], summary: WireContent[]) {
  if (kind === 'text') return textOf(content)
  if (kind === 'reasoning') return textOf(summary)
  return ''
}

function* appendThoughtSummary(step: OpenStep, value: unknown)
  : Generator<ProtocolStreamChunk> {
  const content = thoughtSummaryContent(value)
  const text = textOf(content)
  step.summary.push(...content)
  step.text.append(text)
  if (text.length > 0) yield { type: 'reasoning-delta', index: step.index, text, kind: 'summary' }
}

export function* translateStepDelta(step: OpenStep, delta: NonNullable<WireStreamEvent['delta']>)
  : Generator<ProtocolStreamChunk> {
  switch (deltaAction(step.kind, delta.type)) {
    case DELTA.text:
      if (typeof delta.text === 'string') {
        step.text.append(delta.text)
        yield { type: 'text-delta', index: step.index, text: delta.text }
      }
      return
    case DELTA.annotations:
      step.annotations.push(...annotationsOf(delta.annotations))
      return
    case DELTA.signature:
      if (typeof delta.signature === 'string') step.signature = delta.signature
      return
    case DELTA.summary:
      yield* appendThoughtSummary(step, delta.content)
      return
    case DELTA.arguments:
      if (typeof delta.arguments === 'string') yield appendArguments(step, delta.arguments)
  }
}

function appendArguments(step: OpenStep, text: string): ProtocolStreamChunk {
  step.arguments.append(text)
  return { type: 'tool-call-delta', index: step.index, id: ToolCallId(step.callId),
    ...(step.name.length === 0 ? {} : { name: step.name }), argumentsDelta: text }
}
