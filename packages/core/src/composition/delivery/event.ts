import type { ObservationEvent } from '../../observation/index.ts'
import { hasStableDeliveryPrivacy, sanitizeObservationEvent,
  usesDefaultEventSerializer } from '../../observation/privacy.ts'
import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'
import { DeliveryDataError } from './data.ts'
import { isRuntimeResource, type RuntimeObservationResource } from './resource.ts'

const hooks = {
  DeliveryDataError, isRuntimeResource, hasStableDeliveryPrivacy, sanitizeObservationEvent,
  usesDefaultEventSerializer, prepared: new WeakMap<ObservationEvent, unknown>(),
}

export function isPreparedEvent(event: ObservationEvent): boolean { return hooks.prepared.has(event) }

export function preparedEventBytes(event: ObservationEvent): number {
  return requireRustRuntime().coreJsGlue('terminalAccounting', ['eventBytes', hooks, event]) as number
}

export function reusablePreparedEventBytes(event: ObservationEvent): number | undefined {
  return requireRustRuntime().coreJsGlue('terminalAccounting', ['reusableEventBytes', hooks, event]) as number
    | undefined
}

export function prepareDeliveryEvent(
  input: ObservationEvent, resource: RuntimeObservationResource, content?: 'none' | 'metadata',
): ObservationEvent {
  return requireRustRuntime().coreJsGlue('terminalAccounting', ['prepareEvent', hooks, input, resource,
    content]) as ObservationEvent
}

export function registerPreparedEvent(event: ObservationEvent, content: 'none' | 'metadata', bytes: number) {
  hooks.prepared.set(event, { resource: event.resource, content, bytes, defaultSerialization: true })
  return event
}
