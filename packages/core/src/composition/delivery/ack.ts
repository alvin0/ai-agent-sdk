import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'
import { arrayData, objectValue, ownData } from '../common/data.ts'
import type { ObservationDeliveryAck, ObservationDeliveryBatch } from '../exporter/delivery-types.ts'
import { isPreparedBatch } from './batch.ts'
import { DELIVERY_ERROR_CODES } from './config.ts'

export class DeliveryAckError extends Error {
  readonly code = DELIVERY_ERROR_CODES.ACK_INVALID
  constructor() { super('Observation acknowledgment is invalid'); this.name = 'DeliveryAckError' }
}

/** Validate both namespaces atomically; never apply the valid half of a malformed acknowledgment. */
export function validateDeliveryAck(value: unknown, batch: ObservationDeliveryBatch): ObservationDeliveryAck {
  try {
    const source = objectValue(value)
    if (ownData(source, 'batchId') !== batch.id) throw new DeliveryAckError()
    const prepared = isPreparedBatch(batch)
    const list = (key: string, allowed: readonly string[]): readonly string[] => {
      const input = arrayData(ownData(source, key), allowed.length)
      return Object.freeze(acceptedIds(input, allowed, prepared))
    }
    return Object.freeze({ batchId: batch.id,
      acceptedEventIds: list('acceptedEventIds', batch.events.map(event => event.eventId)),
      acceptedRunIds: list('acceptedRunIds', batch.runRecords.map(record => record.runId)) })
  } catch { throw new DeliveryAckError() }
}

function acceptedIds(input: readonly unknown[], allowed: readonly string[], prepared: boolean): readonly string[] {
  const rust = prepared ? getRustRuntime() : undefined
  if (rust?.deliveryAckIdsText !== undefined || rust?.deliveryAckIds !== undefined) {
    if (input.length === 0) return []
    const maxLength = allowed.reduce((max, id) => Math.max(max, id.length), 0)
    const accepted = input.map(value => {
      if (typeof value !== 'string' || value.length > maxLength) throw new DeliveryAckError()
      return value
    })
    const allowedIds = packIds(allowed), proposedIds = packIds(accepted)
    const valid = rust.deliveryAckIdsText !== undefined
      ? rust.deliveryAckIdsText(allowedIds, proposedIds)
      : rust.deliveryAckIds?.(utf16Units(allowedIds), utf16Units(proposedIds))
    if (valid !== true) throw new DeliveryAckError()
    return accepted
  }
  const ids = new Set<string>()
  return input.map(value => {
    if (typeof value !== 'string' || !allowed.includes(value) || ids.has(value)) throw new DeliveryAckError()
    ids.add(value)
    return value
  })
}

function packIds(ids: readonly string[]): string {
  return ids.map(id => String.fromCharCode(id.length) + id).join('')
}
