/** Reading one exporter's row of a batch checkpoint report. Internal to the delivery scheduler. */
import type { BatchCheckpointReport } from '../delivery/checkpoint.ts'
import type { DeliveryQueueEntry } from './types.ts'

export { reportStatus, weakerBoundary } from '../delivery/checkpoint-policy.ts'

export type ExporterRow = BatchCheckpointReport['exporters'][number]
type RowStatus = ExporterRow['delivery']['status']

/** The exporter answered: it accepted all or part of the batch. */
export function rowDelivered(status: RowStatus): boolean { return status === 'complete' || status === 'partial' }

export function applyExporterAck(
  entries: readonly DeliveryQueueEntry[], delivery: ExporterRow['delivery'], terminal: boolean,
  settle: (entry: DeliveryQueueEntry) => void,
): void {
  if (terminal) {
    for (const entry of entries) settle(entry)
    return
  }
  if (delivery.acceptedEventIds.length === 0 && delivery.acceptedRunIds.length === 0) return
  const events = new Set(delivery.acceptedEventIds)
  const runs = new Set(delivery.acceptedRunIds)
  for (const entry of entries) {
    if ((entry.kind === 'event' ? events : runs).has(entry.id)) settle(entry)
  }
}
