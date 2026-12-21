import { entropyRow } from '../../internal/rust-host/platform-effects.ts'
import { flatRecord } from '../../internal/rust-host/plain.ts'
import { captureLocalObservationEvents, localObservationWriter } from '../../internal/rust-host/local-observation.ts'
import type { ObservationEvent } from '../../observation/event.ts'
import type { CaptureReceipt, ObservationPort } from '../../observation/port.ts'
import { isInactiveObservationPort as inactive } from '../../internal/rust-host/inactive-observation.ts'

import { effectReceipt } from '../../internal/rust-host/run-effect-binding.ts'
export { inactive as isInactiveObservationPort }

type LocalCapture = (port: unknown, events: readonly ObservationEvent[]) => readonly CaptureReceipt[] | undefined
export const embeddingHooks = { inactive, flatRecord, localObservationWriter, entropyRow }
export function embeddingDelivery(local?: LocalCapture) {
  return (port: ObservationPort, event: ObservationEvent, supplied: unknown) =>
    effectReceipt<void>('embedding', 'captureEvent', embeddingHooks, local, port, event, supplied)
}

export const captureEmbeddingEvent = embeddingDelivery(captureLocalObservationEvents)
