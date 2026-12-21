import { expect, it } from 'vitest'
import fixture from '../fixtures/parity/accounting/ledger-host.json'
import { ledgerHostScenario } from '../fixtures/parity/accounting/ledger-host.ts'

it.each(['operational', 'reliable', 'audit'] as const)('replays ledger host behavior in %s mode', async mode => {
  expect(await ledgerHostScenario(mode)).toEqual(fixture[mode])
})
