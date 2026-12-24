import { createOperationId, isSpanId, isTraceId, safeErrorRecord,
  type CorrelationContext, type JsonObject, type ModelInvocationContext, type ObservationEvent,
} from '@alvin0/ai-agent-sdk-core'
import { policy } from '../transport/policy.ts'

type Operation = {
  name: 'sdk.credential.operation' | 'sdk.integration.request'
  data: JsonObject
  failureMessage: string
}

const validSpan = (parent: Partial<CorrelationContext>) => isTraceId(parent.traceId) && isSpanId(parent.spanId)
  && (parent.parentSpanId === null || isSpanId(parent.parentSpanId))

// Resolve application getters before the provider record is built. Keep
// observer objects, span handles, callbacks and clock reads on their host.
export function captureOperation(context: ModelInvocationContext | undefined) {
  if (context == null) return
  const { observation: port, correlation: parent, resource, scope } = context
  if (port === undefined || parent?.runId === undefined || resource === undefined || scope === undefined) return
  if (!validSpan(parent)) return
  return ({ name, data, failureMessage }: Operation) => {
    const startedAt = new Date().toISOString()
    let correlation = parent as CorrelationContext
    let span: ReturnType<typeof port.openSpan> | undefined
    try {
      span = port.openSpan({ name, runId: parent.runId!, parent: correlation, startedAt,
        monotonicMs: scope.monotonicMs() })
      correlation = span.correlation
    } catch { /* observer failures cannot block provider I/O */ }
    const deliver = (phase: 'start' | 'end', fields: JsonObject) => {
      const event: ObservationEvent = { schemaVersion: 1, eventId: createOperationId(), sequence: scope.nextSequence(),
        name, phase, occurredAt: new Date().toISOString(), monotonicMs: scope.monotonicMs(),
        priority: 'critical', resource, correlation, data: fields }
      try { port.capture(event) } catch { /* isolated */ }
    }
    deliver('start', data)
    return (status: 'success' | 'error', error?: unknown) => {
      const time = new Date().toISOString()
      try { span?.end(status, time, scope.monotonicMs()) } catch { /* isolated */ }
      const fields = { ...data, status }
      deliver('end', status === 'success' ? fields :
        { ...fields, error: policy<JsonObject>('operationError', [safeErrorRecord(error), failureMessage]) })
    }
  }
}
