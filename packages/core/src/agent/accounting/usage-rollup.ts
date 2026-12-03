import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { coverageByCode } from '../../observation/usage-coverage-policy.ts'
import { isUsageReportRow } from '../../observation/usage-report-rows.ts'
import type { ModelCallReport } from '../../observation/report.ts'
import type { OperationStatus } from '../../observation/event.ts'
import { OPERATION_KINDS } from './config.ts'
import type { RunOperationCounts, RunUsageReport, TrackedOperationKind } from './report.ts'

const capturedReportLists = new WeakSet<readonly ModelCallReport[]>()

export function trackCapturedModelCallReports(reports: readonly ModelCallReport[]): readonly ModelCallReport[] {
  capturedReportLists.add(reports)
  return reports
}

export function capturedCoverageRollup(reports: readonly ModelCallReport[]): RunUsageReport['coverage'] | undefined {
  const runtime = getRustRuntime()
  if (runtime === undefined || !capturedReportLists.has(reports) || !reports.every(isUsageReportRow)) return undefined
  const rows = new Float64Array(reports.length * 3)
  for (const [index, report] of reports.entries()) {
    const offset = index * 3
    rows[offset] = report.attempts.length
    rows[offset + 1] = coverageByCode.indexOf(report.coverage)
    rows[offset + 2] = report.possiblyBilledAttemptsWithoutUsage
  }
  const result = runtime.usageCoverageRollup(rows)
  return {
    logicalCalls: reports.length, attempts: result[0]!, complete: result[1]!, partial: result[2]!,
    estimated: result[3]!, missing: result[4]!, notApplicable: result[5]!,
    possiblyBilledAttemptsWithoutUsage: result[6]!,
  }
}

const STATUS_WIDTH = 6
const slots = { success: 1, error: 2, aborted: 3, rejected: 4, unknown: 5 } as const

interface Operation {
  readonly kind: TrackedOperationKind
  readonly status?: OperationStatus
}

export function rustOperationCounts(
  operations: Iterable<Operation>, modelCalls: Iterable<ModelCallReport>,
): Record<TrackedOperationKind, RunOperationCounts> | undefined {
  const runtime = getRustRuntime()
  if (runtime === undefined) return undefined
  const rows: number[] = []
  for (const operation of operations) rows.push(operationRow(operation.kind, operation.status ?? 'unknown'))
  for (const report of modelCalls) {
    rows.push(operationRow('model-call', report.status))
    for (const attempt of report.attempts) rows.push(operationRow('provider-attempt', attempt.status))
  }
  const counts = runtime.operationStatusRollup(Uint8Array.from(rows))
  if (counts.length !== OPERATION_KINDS.length * STATUS_WIDTH) throw new Error('Invalid operation rollup width')
  return Object.fromEntries(OPERATION_KINDS.map((kind, index) =>
    [kind, decodeOperation(counts, index * STATUS_WIDTH)])) as Record<TrackedOperationKind, RunOperationCounts>
}

function operationRow(kind: TrackedOperationKind, status: OperationStatus): number {
  return OPERATION_KINDS.indexOf(kind) * STATUS_WIDTH + slots[status]
}

function decodeOperation(counts: Float64Array, offset: number): RunOperationCounts {
  return {
    total: counts[offset]!, success: counts[offset + 1]!, error: counts[offset + 2]!,
    aborted: counts[offset + 3]!, rejected: counts[offset + 4]!, unknown: counts[offset + 5]!,
  }
}
