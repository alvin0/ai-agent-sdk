import { observationPolicy } from '../internal/rust-host/observation.ts'
import { deepFreeze } from '../primitives/freeze.ts'
import type { CorrelationContext, ObservationRunScope } from './context.ts'

export function runScope(clock: () => number): ObservationRunScope {
  let next = 1
  const origin = clock()
  return Object.freeze({
    nextSequence() {
      if (!Number.isSafeInteger(next)) return observationPolicy<number>('sequence', next)
      return next++
    },
    monotonicMs() { return Math.max(0, clock() - origin) },
  })
}

export function checkedId(kind: 'traceId' | 'spanId', value: unknown) {
  return observationPolicy<boolean>(kind, typeof value === 'string' ? value : null)
}

export function header(context: Pick<CorrelationContext, 'traceId' | 'spanId'>) {
  return observationPolicy<string>('traceparent', [String(context.traceId), String(context.spanId)])
}

export function copyCorrelation(context: CorrelationContext) {
  return deepFreeze({ ...context })
}
