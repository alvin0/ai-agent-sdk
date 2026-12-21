import { expect, it } from 'vitest'
import { applyModelCallUsagePolicy, type UsagePolicyResult } from '../../packages/core/src/agent/accounting/ledger-policy.ts'
import { getUsageTotals } from '../../packages/core/src/agent/accounting/usage.ts'
import type { ModelCallReport, SafeErrorRecord } from '../../packages/core/src/observation/index.ts'
import fixture from '../fixtures/parity/accounting/usage-glue.json'

it.each(fixture.decisions)('replays TypeScript ledger usage decision %#', async row => {
  const errors: SafeErrorRecord[] = [{ type: 'Error', code: 'PRIOR', message: 'prior' }]
  let result: UsagePolicyResult | undefined
  await applyModelCallUsagePolicy({
    report: row.report as unknown as ModelCallReport,
    request: { provider: 'fixture', model: 'fixture', messages: [] },
    action: row.action,
    errors,
    runId: 'parity-run',
    signal: new AbortController().signal,
    policyErrorIndex: 0,
    closed: () => false,
    usagePolicy: {
      estimateTimeoutMs: 1000,
      onMissing: 'warn',
    },
    finish(value) {
      result = value
      return { report: value.accepted, usageRequired: value.usageRequired, usageUnavailable: false }
    },
  })
  expect(result).toEqual(row.result)
  expect(errors).toEqual(row.errors)
})

it('replays the TypeScript public token totals', () => {
  expect(getUsageTotals({ reported: fixture.reported })).toEqual(fixture.totals)
})
