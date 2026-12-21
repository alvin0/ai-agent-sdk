import { expect, it } from 'vitest'
import { RunLedger } from '../../packages/core/src/agent/accounting/ledger.ts'
import { NOOP_OBSERVATION_PORT, type ObservationPort } from '../../packages/core/src/observation/index.ts'
import recording from '../fixtures/parity/accounting/transactions.json'

it.each(recording.cases)('replays recorded ledger transactions in $defectMode mode', async row => {
  const events: unknown[][] = []
  const capture: ObservationPort['capture'] = event => {
    events.push([event.name, event.phase, event.data?.status ?? null])
    return { eventId: event.eventId, status: 'accepted', durable: false, boundary: 'none' }
  }
  const ledger = new RunLedger({
    runId: 'run', agentId: 'agent', mode: 'basic', maxTurns: 1, limits: { maxToolCalls: 1 },
    defectMode: row.defectMode as 'production' | 'test',
    observation: {
      ...NOOP_OBSERVATION_PORT, mode: row.mode as ObservationPort['mode'], capture,
      async checkpoint(event) { return this.capture(event) },
    },
  })
  const steps = recording.operations.map(([kind, a, b]) => outcome(() => kind === 'start'
    ? ledger.startOperation(a as Parameters<RunLedger['startOperation']>[0], { operationId: b! })
    : ledger.endOperation(a!, b as Parameters<RunLedger['endOperation']>[1])))
  const { status, errors, operationCounts, delivery } = await ledger.finalize('success', true)
  const late = outcome(() => ledger.startOperation('hook', { operationId: 'late' }))
  expect({ steps, events, late, final: { status, errors, operationCounts, delivery,
    terminalAuditFailure: ledger.terminalAuditFailure } }).toEqual({
    steps: row.steps, events: row.events, late: row.late, final: row.final,
  })
})

function outcome(action: () => string | void) {
  try { return action() ?? null }
  catch (error) {
    const { name, message, code } = error as Error & { code?: string }
    return { name, message, ...(code === undefined ? {} : { code }) }
  }
}
