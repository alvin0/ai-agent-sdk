import { entropyRow } from '../../internal/rust-host/platform-effects.ts'
import { flatRecord } from '../../internal/rust-host/plain.ts'
import { captureLocalObservationEvents, localObservationWriter } from '../../internal/rust-host/local-observation.ts'
import type { ObservationEvent } from '../../observation/event.ts'
import type { CaptureReceipt, ObservationPort } from '../../observation/port.ts'
import { isInactiveObservationPort as inactive } from '../../internal/rust-host/inactive-observation.ts'

// The exporter capability alone does not describe the local diagnostic ring.
// That sink still consumes attempt, call and batch events with no exporters.
export function isInactiveObservationPort(port: unknown): boolean {
  return inactive(port) && !(port && typeof port === 'object' && 'diagnostics' in port)
}

type LocalCapture = (port: unknown, events: readonly ObservationEvent[]) => readonly CaptureReceipt[] | undefined

// The embedding span has already assigned sequence and correlation, validated
// reported usage and frozen the SDK projection. Do not inspect a caller port,
// run a serializer, or send a user-supplied context through the packet path.
export function embeddingDelivery(local?: LocalCapture) {
  return (port: ObservationPort, event: ObservationEvent, supplied: unknown) => {
    if (local && supplied == null && inactive(port) &&
      !('attributes' in event.resource) && flatRecord(event.resource, 'reported') && localData(event)) {
      const receipts = local(port, [event])
      if (receipts !== undefined) return
    }
    port.capture(event)
  }
}

export const captureEmbeddingEvent = embeddingDelivery(captureLocalObservationEvents)

function localData(event: ObservationEvent) {
  return !Object.hasOwn(event.data, 'error') && flatRecord(event.correlation, 'reported') && flatRecord(event.data, 'reported') &&
    (!Object.hasOwn(event.data, 'status') || event.data['status'] === 'success')
}

export const embeddingHooks = { inactive, flatRecord, localData, localObservationWriter, entropyRow }
