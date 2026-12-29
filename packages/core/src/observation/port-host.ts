import { header } from './context-host.ts'
import { observationPolicy } from '../internal/rust-host/observation.ts'
import { deepFreeze } from '../primitives/freeze.ts'
import { createSpanId, createTraceId } from './context.ts'
import type { CorrelationContext } from './context.ts'
import type { ObservationEvent } from './event.ts'
import type { CaptureReceipt, ObservationDeliverySummary, ObservationSpan, OpenObservationSpanInput } from './port.ts'

function text(value: unknown) {
  return typeof value === 'string' ? value : null
}

// Read the untrusted receiver in order, without serializing it or any of its children.
function receiptFacts(value: unknown) {
  if (typeof value !== 'object' || value === null) return
  try {
    const fields = value as CaptureReceipt
    const eventId = text(fields.eventId)
    const status = text(fields.status)
    const durable = fields.durable
    const boundary = text(fields.boundary)
    const reason = fields.reason
    return { eventId, status, durable: typeof durable === 'boolean' ? durable : null,
      boundary, reason: reason === undefined ? undefined : text(reason) }
  } catch {
    throw new TypeError('observation receipt properties could not be read')
  }
}

export function checkedReceipt(value: unknown, eventId: string): CaptureReceipt {
  return Object.freeze(observationPolicy<CaptureReceipt>('receipt', { receipt: receiptFacts(value), eventId }))
}

export function openCoreSpan(input: OpenObservationSpanInput): ObservationSpan {
  const correlation = deepFreeze({
    traceId: input.parent?.traceId ?? createTraceId(),
    spanId: createSpanId(),
    parentSpanId: input.parent?.spanId ?? null,
    runId: input.runId,
    ...input.correlation,
  })
  const traceparent = header(correlation)
  return Object.freeze({ correlation, traceparent, end(_status: string, _at: string, _clock: number) {} })
}

const optionalKeys = [
  'conversationId', 'turnId', 'modelCallId', 'attemptId', 'toolCallId', 'providerRequestId', 'sessionId',
] as const

function requiredFields(source: CorrelationContext) {
  const traceId = text(source.traceId)
  const spanId = text(source.spanId)
  const parent = source.parentSpanId
  const runId = text(source.runId)
  const parentSpanId = parent === null ? null : text(parent) ?? false
  return { traceId, spanId, parentSpanId, runId }
}

function readSpan(value: ObservationSpan) {
  const fields = value.correlation
  if (typeof fields !== 'object' || fields === null) return
  const base = requiredFields(fields)
  // The first verdict is observable. A malformed identity stops before optional getters.
  if (!observationPolicy<boolean>('spanIdentity', base)) return
  const optional: Partial<Record<keyof CorrelationContext, string>> = {}
  for (const key of optionalKeys) {
    const item = fields[key]
    if (item === undefined) continue
    if (typeof item !== 'string' || !item.length) return
    optional[key] = item
  }
  const traceparent = text(value.traceparent)
  const end = value.end
  const packet = { correlation: { ...base, ...optional }, traceparent, hasEnd: typeof end === 'function' }
  const snapshot = observationPolicy<Omit<ObservationSpan, 'end'> | null>('spanPacket', packet)
  if (!snapshot) return
  return deepFreeze<ObservationSpan>({ ...snapshot, end(status, at, clock) {
    Reflect.apply(end, value, [status, at, clock])
  } })
}

export function copySpan(value: unknown): ObservationSpan | undefined {
  if (typeof value !== 'object' || value === null) return
  try { return readSpan(value as ObservationSpan) } catch { return }
}

export function checkedSpan(value: unknown): value is ObservationSpan {
  return copySpan(value) !== undefined
}

export function noDelivery(): ObservationDeliverySummary {
  return deepFreeze(observationPolicy<ObservationDeliverySummary>('disabledDelivery', null))
}

export function capture(event: ObservationEvent): CaptureReceipt {
  return Object.freeze(observationPolicy<CaptureReceipt>('busReceipt',
    { eventId: event.eventId, status: 'disabled', boundary: 'none' }))
}

export function checkpoint(event: ObservationEvent): Promise<CaptureReceipt> {
  return Promise.resolve(capture(event))
}
