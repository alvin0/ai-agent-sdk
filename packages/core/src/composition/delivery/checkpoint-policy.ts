import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { ObservationBoundary } from '../../observation/index.ts'
import type { BatchCheckpointReport, ExporterCheckpointReport } from './checkpoint.ts'

type CheckpointFacts = Omit<BatchCheckpointReport, 'exporters'>
type OpenStatus = Exclude<BatchCheckpointReport['status'], 'closed'>

const BOUNDARIES = ['none', 'local-durable', 'remote-acknowledged'] as const
const STATUSES = ['incomplete', 'required-complete', 'complete', 'closed'] as const
const REQUIRED = 4
const COMPLETE = 8

export function reportStatus(complete: boolean, requiredComplete: boolean): OpenStatus {
  if (complete) return 'complete'
  return requiredComplete ? 'required-complete' : 'incomplete'
}

export function weakerBoundary(left: ObservationBoundary, right: ObservationBoundary): ObservationBoundary {
  return boundaryRank(left) <= boundaryRank(right) ? left : right
}

function boundaryRank(value: ObservationBoundary): number {
  if (value === 'remote-acknowledged') return 2
  return value === 'local-durable' ? 1 : 0
}

export function checkpointFacts(rows: readonly ExporterCheckpointReport[], sealed: boolean): CheckpointFacts {
  const rust = getRustRuntime()
  if (rust?.deliveryCheckpointFacts !== undefined && rows.every(row => BOUNDARIES.includes(row.selectedBoundary))) {
    const flags = Uint8Array.from(rows, row => boundaryRank(row.selectedBoundary)
      | (row.requirement === 'required' ? REQUIRED : 0) | (row.delivery.complete ? COMPLETE : 0))
    const outcome = rust.deliveryCheckpointFacts(flags, sealed)
    return { status: STATUSES[outcome & 3]!, requiredComplete: (outcome & REQUIRED) !== 0,
      complete: (outcome & COMPLETE) !== 0, reachedBoundary: BOUNDARIES[outcome >>> 4]! }
  }
  const required = rows.filter(row => row.requirement === 'required')
  const requiredComplete = required.every(row => row.delivery.complete)
  const complete = rows.every(row => row.delivery.complete)
  const reachedBoundary = requiredComplete && required.length > 0
    ? required.map(row => row.selectedBoundary).reduce(weakerBoundary) : 'none'
  return { status: sealed ? 'closed' : reportStatus(complete, requiredComplete),
    requiredComplete: !sealed && requiredComplete, complete: !sealed && complete,
    reachedBoundary: sealed ? 'none' : reachedBoundary }
}
