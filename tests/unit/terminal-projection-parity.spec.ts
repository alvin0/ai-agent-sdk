import { expect, it } from 'vitest'
import {
  createRunTerminalRecord, isPreparedTerminal, preparedTerminalBytes,
} from '../../packages/core/src/agent/accounting/delivery/terminal.ts'
import type { LegacyRunReport } from '../../packages/core/src/agent/accounting/report.ts'
import fixture from '../fixtures/parity/accounting/terminal-projection.json'

it.each(fixture)('replays TypeScript terminal projection case %#', row => {
  const prepare = () => createRunTerminalRecord(row.report as unknown as LegacyRunReport, row.sources)
  if (row.error) {
    expect(prepare).toThrow(expect.objectContaining(row.error))
    return
  }
  const record = prepare()
  expect(JSON.stringify(record)).toBe(JSON.stringify(row.record))
  expect(isPreparedTerminal(record)).toBe(true)
  expect(preparedTerminalBytes(record)).toBe(row.bytes)
})
