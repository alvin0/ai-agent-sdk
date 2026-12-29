import { observationPolicy } from '../internal/rust-host/observation.ts'
import type { ObservationEvent } from './event.ts'

function envelope(event: ObservationEvent) {
  return [event.eventId, event.sequence, event.name, event.phase, event.occurredAt, event.monotonicMs,
    event.priority, JSON.stringify(event.resource), JSON.stringify(event.correlation)]
}

export function sameEnvelope(left: ObservationEvent, right: ObservationEvent): boolean {
  return observationPolicy('busEnvelope', [envelope(left), envelope(right)])
}
