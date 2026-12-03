/** Batch sizing for the delivery scheduler. Internal. */
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { DeliveryQueueEntry } from './types.ts'

interface BatchLimits {
  readonly maxBatchEvents: number
  readonly maxBatchBytes: number
}

/**
 * Take the longest prefix from `start` that fits one batch. A batch serializes as
 * `{...,"events":[e1,e2],"runRecords":[r1]}`, so its wire size is the empty envelope
 * plus each item's own size (`entry.bytes`, measured once at admission) plus one
 * comma between siblings. Summing is exact and avoids re-serializing the growing
 * batch for every candidate, which was quadratic in `maxBatchEvents`.
 */
export function selectBatch(
  entries: readonly DeliveryQueueEntry[], start: number, emptyBytes: number,
  limits: BatchLimits,
): DeliveryQueueEntry[] {
  const prefix = getRustRuntime()?.deliveryBatchPrefix
  if (prefix === undefined) return selectTypeScriptBatch(entries, start, emptyBytes, limits)
  const sizes = batchSizes(entries, start, emptyBytes, limits)
  const count = prefix(sizes, emptyBytes, limits.maxBatchBytes)
  if (count < 0) throw new Error('Queue admitted an undeliverable item')
  return entries.slice(start, start + count)
}

function batchSizes(
  entries: readonly DeliveryQueueEntry[], start: number, emptyBytes: number, limits: BatchLimits,
): Float64Array {
  const sizes: number[] = []
  let lowerBound = emptyBytes
  for (let cursor = start; cursor < entries.length && sizes.length < limits.maxBatchEvents; cursor++) {
    const entry = entries[cursor]!
    sizes.push(entry.kind === 'run-record' ? -entry.bytes : entry.bytes)
    lowerBound += entry.bytes
    // Without separator costs this is already too large. Avoid projecting the whole queue for a short batch.
    if (lowerBound > limits.maxBatchBytes) break
  }
  return Float64Array.from(sizes)
}

function selectTypeScriptBatch(
  entries: readonly DeliveryQueueEntry[], start: number, emptyBytes: number, limits: BatchLimits,
): DeliveryQueueEntry[] {
  const selected: DeliveryQueueEntry[] = []
  const siblings = { event: 0, 'run-record': 0 }
  let size = emptyBytes
  for (let cursor = start; cursor < entries.length && selected.length < limits.maxBatchEvents; cursor++) {
    const candidate = entries[cursor]!
    const itemBytes = candidate.bytes
    const next = size + itemBytes + (siblings[candidate.kind] > 0 ? 1 : 0)
    if (selected.length > 0 && next > limits.maxBatchBytes) break
    if (emptyBytes + itemBytes > limits.maxBatchBytes) throw new Error('Queue admitted an undeliverable item')
    selected.push(candidate)
    siblings[candidate.kind]++
    size = next
  }
  return selected
}
