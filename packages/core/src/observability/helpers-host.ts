import { SDK_VERSION, deepFreeze } from '../primitives/index.ts'
import { observationPolicy } from '../internal/rust-host/observation.ts'
import { createOperationId, safeErrorRecord, type ObservationBoundary,
  type ObservationResource, type SafeErrorRecord } from '../observation/index.ts'
import type { FlushResult, ObservationExporterRegistration, ObservabilityOptions } from './types.ts'
import type { FlushOutcome } from './bus-types.ts'

export function safeFailure(error: unknown, message: string): SafeErrorRecord {
  return deepFreeze(observationPolicy<SafeErrorRecord>('safeFailure', { source: safeErrorRecord(error), message }))
}

export function eventIdOf(event: unknown): string {
  try {
    const value = Reflect.get(event as object, 'eventId')
    if (typeof value === 'string' && value.length > 0) return value
  } catch { /* Use a fresh correlation ID for an unreadable event. */ }
  return createOperationId()
}

export function requiredBoundary(registrations: readonly ObservationExporterRegistration[]): ObservationBoundary {
  const boundaries = registrations.filter(row => row.requirement === 'required').map(row => row.boundary)
  return observationPolicy('busRequiredBoundary', boundaries)
}

export function deadlineSignal(timeoutMs: number, external?: AbortSignal): { signal: AbortSignal; clear(): void } {
  const controller = new AbortController()
  const timeout = setTimeout(() => controller.abort(new DOMException('observation deadline exceeded',
    'TimeoutError')), timeoutMs)
  const abort = () => controller.abort(external?.reason ?? new DOMException('observation aborted', 'AbortError'))
  if (external?.aborted === true) abort()
  else external?.addEventListener('abort', abort, { once: true })
  return {
    signal: controller.signal,
    clear() { clearTimeout(timeout); external?.removeEventListener('abort', abort) },
  }
}

export function raceAbort<T>(pending: Promise<T>, signal: AbortSignal): Promise<T> {
  if (signal.aborted) {
    void pending.catch(() => undefined)
    return Promise.reject(signal.reason ?? new Error('observation aborted'))
  }
  return new Promise<T>((resolve, reject) => {
    const abort = () => { cleanup(); reject(signal.reason ?? new Error('observation aborted')) }
    const cleanup = () => signal.removeEventListener('abort', abort)
    signal.addEventListener('abort', abort, { once: true })
    void pending.then(
      value => { cleanup(); resolve(value) },
      error => { cleanup(); reject(error) },
    )
  })
}

export function isTimeoutAbort(signal: AbortSignal): boolean {
  try {
    const reason = signal.reason
    return typeof reason === 'object' && reason !== null
      && Reflect.get(reason, 'name') === 'TimeoutError'
  } catch { return false }
}

export function publicFlushResult(outcome: FlushOutcome): FlushResult {
  return Object.freeze({
    complete: outcome.complete,
    exportedEvents: outcome.exportedEvents,
    pendingEvents: outcome.pendingEvents,
    rejectedCritical: outcome.rejectedCritical,
    timedOut: outcome.timedOut,
  })
}

export { sameEnvelope } from '../observation/envelope-host.ts'

export function busResource(input: ObservabilityOptions): ObservationResource {
  return deepFreeze({
      sdkName: 'ai-agent-sdk',
      sdkVersion: input.resource?.sdkVersion ?? SDK_VERSION,
      ...input.resource?.serviceName === undefined ? {} : { serviceName: input.resource.serviceName },
      ...input.resource?.serviceVersion === undefined ? {} : { serviceVersion: input.resource.serviceVersion },
      runtime: input.resource?.runtime ?? 'unknown',
    })
}

