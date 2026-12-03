import { deepFreeze } from '../../primitives/index.ts'
import { createSpanId, createTraceId, traceparent, type SpanId, type TraceId } from '../../observation/index.ts'
import type { TokenUsage } from '../../stream/index.ts'
import { createTraceIndex } from './trace-index.ts'
export { createSpanId, createTraceId, traceparent }
export type { SpanId, TraceId }

export interface TraceRef {
  readonly traceId: TraceId
  readonly spanId: SpanId
  readonly parentSpanId: SpanId | null
}

export type AgentSpanKind = 'invoke_agent' | 'chat' | 'execute_tool' | 'compact'
export type AgentSpanStatus = 'success' | 'error' | 'aborted' | 'unknown'

export interface TraceSpanStart {
  readonly type: 'span-start'
  readonly trace: TraceRef
  readonly at: string
  readonly name: string
  readonly kind: AgentSpanKind
  readonly attributes?: Readonly<Record<string, unknown>>
  /**
   * What went INTO this step, when the step has an input worth keeping.
   *
   * The counterpart of {@link TraceSpanEnd.output}, and bounded by whoever
   * emits it: a model round's whole request can be a hundred thousand tokens,
   * so what lands here is a summary of the request — the tools offered and the
   * tail of the conversation — not a copy of it. A span with nothing
   * interesting to declare omits the field rather than sending an empty object.
   */
  readonly input?: unknown
}

export interface TraceSpanEnd {
  readonly type: 'span-end'
  readonly trace: TraceRef
  readonly at: string
  readonly status: AgentSpanStatus
  readonly output?: unknown
  readonly usage?: TokenUsage
  readonly error?: { readonly type: string; readonly message: string; readonly code?: string }
}

export type TraceEvent = TraceSpanStart | TraceSpanEnd

export interface AgentProcessSpan {
  readonly traceId: TraceId
  readonly spanId: SpanId
  readonly parentSpanId: SpanId | null
  readonly name: string
  readonly kind: AgentSpanKind
  readonly startedAt: string
  readonly durationMs: number | null
  readonly status: AgentSpanStatus
  readonly attributes?: Readonly<Record<string, unknown>>
  readonly input?: unknown
  readonly output?: unknown
  readonly usage?: TokenUsage
  readonly error?: TraceSpanEnd['error']
  readonly children: readonly AgentProcessSpan[]
}

interface Mutable {
  traceId: TraceId
  spanId: SpanId
  parentSpanId: SpanId | null
  name: string
  kind: AgentSpanKind
  startedAt: string
  durationMs: number | null
  status: AgentSpanStatus
  attributes?: Readonly<Record<string, unknown>>
  input?: unknown
  output?: unknown
  usage?: TokenUsage
  error?: TraceSpanEnd['error']
  children: Mutable[]
}

function createSpan(event: TraceSpanStart): Mutable {
  return {
    traceId: event.trace.traceId,
    spanId: event.trace.spanId,
    parentSpanId: event.trace.parentSpanId,
    name: event.name,
    kind: event.kind,
    startedAt: event.at,
    durationMs: null,
    status: 'unknown',
    ...event.attributes === undefined ? {} : { attributes: event.attributes },
    ...event.input === undefined ? {} : { input: event.input },
    children: [],
  }
}

function endSpan(span: Mutable, event: TraceSpanEnd): void {
  span.status = event.status
  const start = Date.parse(span.startedAt)
  const end = Date.parse(event.at)
  span.durationMs = Number.isFinite(start) && Number.isFinite(end) ? Math.max(0, end - start) : null
  if (event.output !== undefined) span.output = event.output
  if (event.usage !== undefined) span.usage = event.usage
  if (event.error !== undefined) span.error = event.error
}

/** Project span lifecycle events into the nested shape expected by call-graph UIs. */
export function buildTraceTree(events: readonly TraceEvent[]): readonly AgentProcessSpan[] {
  const roots: Mutable[] = []
  const spans: Mutable[] = []
  const index = createTraceIndex()
  try {
    for (const event of events) {
      if (event.type === 'span-start') {
        const span = createSpan(event)
        const parent = index.open(span.spanId, span.parentSpanId)
        spans.push(span)
        const children = spans[parent - 1]?.children ?? roots
        children.push(span)
        continue
      }
      const span = spans[index.latest(event.trace.spanId) - 1]
      if (span !== undefined) endSpan(span, event)
    }
    return deepFreeze(structuredClone(roots))
  } finally {
    index.free?.()
  }
}
