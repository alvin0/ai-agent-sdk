import { compositionPolicy, scalar } from '../../internal/rust-host/composition.ts'
import { arrayData, objectValue, ownData } from '../common/data.ts'
import type { ObservationDeliveryAck, ObservationDeliveryBatch } from '../exporter/delivery-types.ts'
import { isPreparedBatch } from './batch.ts'
import { DELIVERY_ERROR_CODES } from './config.ts'

export class DeliveryAckError extends Error { declare readonly code: string }

function group(source: object, field: string, allowed: unknown[]) {
  let width = 0
  for (const item of allowed) if (typeof item === 'string') width = Math.max(width, item.length)
  const raw = arrayData(ownData(source, field), allowed.length)
  const captured = raw.map(item => typeof item === 'string' && item.length <= width ? item : null)
  return { allowed, accepted: Object.freeze(captured) }
}

type Group = ReturnType<typeof group>
function verify(...groups: Group[]) {
  compositionPolicy('deliveryAck', groups)
}

function capture(value: unknown, batch: ObservationDeliveryBatch) {
  const source = objectValue(value)
  if (ownData(source, 'batchId') !== batch.id) throw new DeliveryAckError()
  const events = group(source, 'acceptedEventIds', batch.events.map(item => scalar(item.eventId)))
  // A prepared batch already has unique IDs. Only a proven prefix can be
  // captured alongside the run IDs. Stop before their getters on a bad event ID.
  const together = isPreparedBatch(batch) && events.accepted.every((id, i) => id === events.allowed[i])
  if (!together) verify(events)
  const records = group(source, 'acceptedRunIds', batch.runRecords.map(item => scalar(item.runId)))
  if (together) verify(events, records)
  else verify(records)
  return Object.freeze({ batchId: batch.id, acceptedEventIds: events.accepted as readonly string[],
    acceptedRunIds: records.accepted as readonly string[] })
}

export function validateDeliveryAck(value: unknown, batch: ObservationDeliveryBatch): ObservationDeliveryAck {
  try { return capture(value, batch) }
  catch {
    const error = new DeliveryAckError('Observation acknowledgment is invalid')
    Object.assign(error, { code: DELIVERY_ERROR_CODES.ACK_INVALID, name: 'DeliveryAckError' })
    throw error
  }
}
