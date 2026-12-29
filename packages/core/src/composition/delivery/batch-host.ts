import type { ObservationEvent } from '../../observation/index.ts'
import type { RuntimePlatform } from '../../platform/adapter.ts'
import { compositionPolicy, requireCompositionRuntime, scalar } from '../../internal/rust-host/composition.ts'
import { arrayData } from '../common/data.ts'
import type { ObservationDeliveryBatch, RunTerminalRecord } from '../exporter/delivery-types.ts'
import { DeliveryDataError, bytes } from './data.ts'
import { isRuntimeResource, type RuntimeObservationResource } from './resource.ts'
import { preparedTerminalBytes } from './terminal.ts'
import { prepareDeliveryEvent, preparedEventBytes } from './event.ts'
import type { DeliveryBatchOptions } from './batch.ts'

const prepared = new WeakSet<ObservationDeliveryBatch>()
const envelopeSizes = new WeakMap<RuntimeObservationResource, number>()
type Input = { events: readonly ObservationEvent[]; records: readonly RunTerminalRecord[] }
type Items = { events: ObservationEvent[]; runRecords: RunTerminalRecord[] }

export function isPreparedBatch(batch: ObservationDeliveryBatch): boolean {
  return prepared.has(batch)
}

export function deliveryBatchEnvelopeBytes(resource: RuntimeObservationResource): number {
  if (!isRuntimeResource(resource)) throw new DeliveryDataError()
  let size = envelopeSizes.get(resource)
  if (size === undefined) {
    size = bytes({ id: '0'.repeat(32), resource, events: [], runRecords: [] })
    envelopeSizes.set(resource, size)
  }
  return size
}

function publish(resource: RuntimeObservationResource, id: string, items: Items) {
  const events = Object.freeze(items.events)
  const runRecords = Object.freeze(items.runRecords)
  const batch = Object.freeze({ id, resource, events, runRecords })
  prepared.add(batch)
  return batch
}

function issue(resource: RuntimeObservationResource, platform: RuntimePlatform, items: Items) {
  return (op: string, value: unknown) => {
    if (op === 'random') return platform.randomHex(value as number)
    if (op === 'serialized') return bytes({ id: value, resource, ...items })
    return null
  }
}

function eventFact(event: ObservationEvent) {
  return { bytes: preparedEventBytes(event), id: event.eventId }
}

function recordFact(record: RunTerminalRecord) {
  return { bytes: preparedTerminalBytes(record), id: record.runId }
}

/** Queue selections contain SDK-owned arrays and prevalidated entries. */
export function createSelectedBatch(resource: RuntimeObservationResource, input: Input, platform: RuntimePlatform,
  options: DeliveryBatchOptions = {}): ObservationDeliveryBatch {
  try {
    const envelope = deliveryBatchEnvelopeBytes(resource)
    const events = input.events.map(event => prepareDeliveryEvent(event, resource, options.content))
    const runRecords = input.records.slice()
    const items = { events, runRecords }
    const facts = { ...options, envelope, events: events.map(eventFact), records: runRecords.map(recordFact) }
    const id = compositionPolicy<string>('deliveryBatch', facts, issue(resource, platform, items))
    return publish(resource, id, items)
  } catch { throw new DeliveryDataError() }
}

/** Caller-owned options and lists can have throwing getters. Rust stops at the first rejected field. */
function collect(state: { resource: RuntimeObservationResource; input: Input; options: DeliveryBatchOptions },
  items: Items, identify: ReturnType<typeof issue>) {
  const { resource, input, options } = state
  const { events, records } = input
  let rawEvents: readonly ObservationEvent[], rawRecords: readonly RunTerminalRecord[]
  return (op: string, value: unknown) => {
    switch (op) {
      case 'option': return scalar(options[value as keyof DeliveryBatchOptions])
      case 'lists':
        rawEvents = arrayData(events, value as number) as readonly ObservationEvent[]
        rawRecords = arrayData(records, value as number) as readonly RunTerminalRecord[]
        return [rawEvents.length, rawRecords.length]
      case 'envelope': return deliveryBatchEnvelopeBytes(resource)
      case 'event': {
        const [index, content] = value as [number, 'none' | 'metadata']
        const event = prepareDeliveryEvent(rawEvents[index]!, resource, content)
        items.events.push(event)
        return eventFact(event)
      }
      case 'record': {
        const [index] = value as [number]
        const record = rawRecords[index]!
        const fact = recordFact(record)
        items.runRecords.push(record)
        return fact
      }
      default: return identify(op, value)
    }
  }
}

export function createDeliveryBatch(resource: RuntimeObservationResource, input: Input, platform: RuntimePlatform,
  options: DeliveryBatchOptions = {}): ObservationDeliveryBatch {
  requireCompositionRuntime()
  try {
    if (!isRuntimeResource(resource)) throw new DeliveryDataError()
    const items: Items = { events: [], runRecords: [] }
    const read = collect({ resource, input, options }, items, issue(resource, platform, items))
    const id = compositionPolicy<string>('deliveryBatch', null, read)
    return publish(resource, id, items)
  } catch { throw new DeliveryDataError() }
}
