import type { ObservationEvent } from '../../observation/index.ts'
import { hasStableDeliveryPrivacy, MAX_EVENT_BYTES, sanitizeObservationEvent,
  usesDefaultEventSerializer } from '../../observation/privacy.ts'
import { DeliveryDataError, bytes } from './data.ts'
import { isRuntimeResource, type RuntimeObservationResource } from './resource.ts'

type Content = 'none' | 'metadata'
type Prepared = {
  resource: ObservationEvent['resource']; content: Content; bytes: number; defaultSerialization: boolean
}
const prepared = new WeakMap<ObservationEvent, Prepared>()

export function isPreparedEvent(event: ObservationEvent): boolean { return prepared.has(event) }

export function preparedEventBytes(event: ObservationEvent): number {
  const entry = prepared.get(event)
  if (!entry) throw new DeliveryDataError()
  return entry.bytes
}

export function reusablePreparedEventBytes(event: ObservationEvent): number | undefined {
  const entry = prepared.get(event)
  if (entry?.defaultSerialization && usesDefaultEventSerializer()) return entry.bytes
  return undefined
}

function validate(resource: RuntimeObservationResource, content: Content) {
  if (!isRuntimeResource(resource) || (content !== 'none' && content !== 'metadata')) throw new DeliveryDataError()
}

export function prepareDeliveryEvent(
  input: ObservationEvent, resource: RuntimeObservationResource, content: Content = 'none',
): ObservationEvent {
  try {
    validate(resource, content)
    const prior = prepared.get(input)
    if (prior?.resource === resource && prior.content === content) return input
    const safe = hasStableDeliveryPrivacy(input, content) ? input
      : sanitizeObservationEvent(input, { content, redactors: [], includeErrorStacks: false })
    const event = Object.freeze({ ...safe, resource })
    const defaultSerialization = usesDefaultEventSerializer()
    const size = bytes(event)
    if (size > MAX_EVENT_BYTES) throw new DeliveryDataError()
    prepared.set(event, { resource, content, bytes: size, defaultSerialization })
    return event
  } catch { throw new DeliveryDataError() }
}

export function registerPreparedEvent(event: ObservationEvent, content: Content, bytes: number) {
  prepared.set(event, { resource: event.resource, content, bytes, defaultSerialization: true })
  return event
}
