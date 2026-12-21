import { effectReceipt } from "./run-effect-binding.ts"
import type { CaptureReceipt, ObservationEvent } from '../../observation/index.ts'
import { performWire } from './host-executor.ts'
import type { DiagnosticRing, DiagnosticRingOptions } from '../../composition/diagnostics/ring.ts'
import { DIAGNOSTIC_LIMITS } from '../../composition/diagnostics/config.ts'
import { deliveryBatchEnvelopeBytes } from '../../composition/delivery/batch.ts'
import { count, DeliveryDataError } from '../../composition/delivery/data.ts'
import { reusablePreparedEventBytes } from '../../composition/delivery/event.ts'
import { isRuntimeResource, type RuntimeObservationResource } from '../../composition/delivery/resource.ts'
import { serializedEventBytes } from '../../observation/privacy.ts'
import { deepFreeze } from '../../primitives/freeze.ts'

export interface LocalQueue {
  apply(operation: string, packet: string): string
  captureLocal(packet: string): string
}
type Store = { content: 'none' | 'metadata' }
const stores = new WeakMap<Store, LocalQueue>()
const ports = new WeakMap<object, LocalQueue>()
const { stringify, parse } = JSON
// A local producer may hold an ordered Rust packet until call completion.
// Flush before another producer, an ordinary record or a diagnostic read.
// At most one callback per live queue, with no references after release.
const guarded = new WeakSet<LocalQueue>()
const pending = new WeakMap<LocalQueue, () => void>()
const transport = { stringify, parse, deepFreeze }

function installGuard(queue: LocalQueue) {
  const apply = queue.apply.bind(queue)
  return Reflect.defineProperty(queue, 'apply', { configurable: true, value(operation: string, packet: string) {
    return effectReceipt<string>('localObservation', 'apply', queue, pending, apply, operation, packet)
  } })
}

export function localObservationWriter(port: object, send: () => void) {
  const queue = ports.get(port)
  return queue && effectReceipt<{ publish(packet: string): boolean; reserve(): void; release(): void } | undefined>(
    'localWriter', transport, queue, guarded, installGuard, pending, send,
  )
}

export function retainLocalQueue(store: Store, binding: LocalQueue): void {
  stores.set(store, binding)
}

/**
 * Data-only SDK events. The sender retains responsibility for allocating ids,
 * sequence numbers and clocks. Undefined means no admission took place.
 * Do not pass user objects, error instances or events with accessors here.
 */
export function captureLocalObservationEvents(
  port: unknown, events: readonly ObservationEvent[],
): readonly CaptureReceipt[] | undefined {
  const queue = ports.get(port as object)
  if (!queue) return undefined
  return effectReceipt('localObservation', 'capture', queue, pending, events, transport)
}

/** Called only by Rust for a local-only port after checking all exporter and callback capabilities. */
export function bindLocalDiagnostics(
  port: object, store: Store, resource: RuntimeObservationResource, options: DiagnosticRingOptions,
): DiagnosticRing | undefined {
  const queue = stores.get(store)
  return queue && effectReceipt('localRing', queue, store, resource, options, {
    count, limits: DIAGNOSTIC_LIMITS, envelope: deliveryBatchEnvelopeBytes, stringify, parse, isRuntimeResource,
    resource, DeliveryDataError, deepFreeze, performWire, reusablePreparedEventBytes, serializedEventBytes,
  }, ports, port, pending)
}
