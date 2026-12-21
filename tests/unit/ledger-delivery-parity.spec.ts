import { expect, it } from 'vitest'
import {
  applyReceipt, deliverySummary, mergeDelivery, resolveUsagePolicy, type DeliveryTracker,
} from '../../packages/core/src/agent/accounting/ledger-support.ts'
import type { UsagePolicy } from '../../packages/core/src/agent/accounting/report.ts'
import type { CaptureReceipt, ObservationDeliverySummary, ObservationPort } from '../../packages/core/src/observation/index.ts'
import fixture from '../fixtures/parity/accounting/delivery.json'

it('replays ledger usage policy validation before the estimator runs', () => {
  for (const [index, raw] of fixture.cases.entries()) {
    const input = raw?.estimator === undefined ? raw ?? undefined : {
      ...raw, estimator: { ...raw.estimator, estimate() {} },
    }
    const expected = fixture.policies[index]!
    const run = () => resolveUsagePolicy(input as UsagePolicy)
    if (expected.error) expect(run).toThrow(expect.objectContaining(expected.error))
    else expect(JSON.parse(JSON.stringify(run()))).toEqual(expected.value)
  }
})

it('replays critical delivery receipts, merges and completion criteria', () => {
  const tracker: DeliveryTracker = { accepted: 0, rejected: 0, pending: 0, reached: 'none' }
  for (const [index, [kind, input]] of fixture.operations.entries()) {
    if (kind === 'receipt') applyReceipt(tracker, input as CaptureReceipt)
    else mergeDelivery(tracker, input as ObservationDeliverySummary)
    expect(deliverySummary({} as ObservationPort, 'audit', tracker)).toEqual(fixture.delivery[index])
  }
})
