import type { CorrelationContext, SpanId, TraceId } from '../../observation/context.ts'
import type { ObservationDeliverySummary, ObservationSpan, OpenObservationSpanInput } from '../../observation/port.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
import { UnsupportedRuntimeError } from '../../platform/unsupported-error.ts'
import { requireRustRuntime } from '../rust-runtime/index.ts'
import { entropySource } from './platform-effects.ts'

type Identity = { traceId: TraceId; spanId: SpanId; traceparent: string }

export interface SpanOpening {
  modelCallId?: string
  span?: Identity
  disabled?: ObservationDeliverySummary
}

/** Capture each draw at its original call site. On zero, Rust decides whether to retry
 * before the caller can observe another clock, getter or draw. */
export function sampleIdentifier(width: 8 | 16): string {
  const draw = entropySource()
  for (let attempt = 1; ; attempt++) {
    const raw = draw(width)
    if (raw.length === width && raw !== '\0'.repeat(width)) return raw
    const retry = requireRustRuntime().randomDraw(raw, 'raw', attempt)
    if (retry == null) throw new UnsupportedRuntimeError('crypto.getRandomValues')
    if (retry !== '') return retry
  }
}

/** The constant operational mode belongs to the frozen no-op port. */
export function modelSpan<T extends SpanOpening>(
  packet: (operation: string, facts: object) => T, trace?: TraceId, modelDraw?: string,
): T {
  // A caller's getter may return a different value the second time. Do not
  // serialize a live object. Let the ordinary port capture it in that case.
  if (trace != null && typeof trace !== 'string') return packet('plan', { mode: 'operational', modelDraw })
  const traceDraw = trace == null ? sampleIdentifier(16) : undefined
  const local = { trace: trace ?? undefined, traceDraw, spanDraw: sampleIdentifier(8) }
  return packet('plan', { mode: 'operational', modelDraw, local })
}

export function localSpan(ids: Identity, request: OpenObservationSpanInput): ObservationSpan {
  const { traceId, spanId, traceparent } = ids
  const correlation = deepFreeze<CorrelationContext>({
    traceId, spanId, parentSpanId: request.parent?.spanId ?? null, runId: request.runId, ...request.correlation,
  })
  return Object.freeze({ correlation, traceparent, end(_status: string, _at: string, _clock: number) {} })
}
