import { expect, it } from 'vitest'
import * as ledger from '../../packages/core/src/agent/accounting/ledger-support.ts'
import type { RunLedgerLimits, UsagePolicy } from '../../packages/core/src/agent/accounting/report.ts'
import type {
  CaptureReceipt, DeliveryMode, ObservationDeliverySummary, ObservationPort, SafeErrorRecord,
} from '../../packages/core/src/observation/index.ts'
import fixture from '../fixtures/parity/accounting/ledger-support-glue.json'

it('replays TypeScript ledger support limits, delivery, and projections', () => {
  const tracker: ledger.DeliveryTracker = { accepted: 0, rejected: 0, pending: 0, reached: 'none' }
  for (const { operation, input, error, value, frozen } of fixture) {
    const run = (): unknown => {
      switch (operation) {
        case 'limits': return ledger.resolveLimits((input ?? undefined) as RunLedgerLimits | undefined)
        case 'usagePolicy': return ledger.resolveUsagePolicy((input ?? undefined) as UsagePolicy | undefined)
        case 'receipt':
          ledger.applyReceipt(tracker, input as CaptureReceipt)
          return { ...tracker }
        case 'merge':
          ledger.mergeDelivery(tracker, input as ObservationDeliverySummary)
          return { ...tracker }
        case 'summary': return ledger.deliverySummary({} as ObservationPort, input as DeliveryMode, tracker)
        case 'serializedBytes': return ledger.ledgerSerializedBytes(input ?? undefined)
        case 'errorData': return ledger.errorData(input as SafeErrorRecord)
        case 'limit': return ledger.ledgerLimit(input as string)
        default: throw new Error('Unexpected ledger support recording: ' + operation)
      }
    }
    if (error !== undefined) {
      expect(run).toThrow(expect.objectContaining(error))
    } else {
      const actual = run()
      expect(JSON.parse(JSON.stringify(actual))).toEqual(value)
      expect(Object.isFrozen(actual)).toBe(frozen)
    }
  }
})
