import { RunLedger } from '../../../../packages/core/src/agent/accounting/ledger.ts'
import { NOOP_OBSERVATION_PORT, type ObservationEvent, type ObservationPort } from '../../../../packages/core/src/observation/index.ts'

export async function ledgerHostScenario(mode: ObservationPort['mode']): Promise<Record<string, unknown>> {
  const calls: unknown[] = []
  const port: ObservationPort = {
    ...NOOP_OBSERVATION_PORT, mode,
    capture(event: ObservationEvent) {
      calls.push([this === port, 'capture', event.name, event.phase, event.data.status ?? null])
      return { eventId: event.eventId, status: 'accepted', durable: true, boundary: 'remote-acknowledged' }
    },
    async checkpoint(event: ObservationEvent) {
      calls.push([this === port, 'checkpoint', event.name, event.phase, event.data.status ?? null])
      return { eventId: event.eventId, status: 'accepted', durable: false, boundary: 'none' }
    },
  }
  const ledger = new RunLedger({ agentId: 'parity', runId: 'parity-run', mode: 'basic', maxTurns: 4, observation: port })
  const turn = ledger.startOperation('turn', { operationId: 'parity-turn' })
  ledger.endOperation(turn, 'success', { data: { detail: 'retained' } })
  ledger.startOperation('tool', { operationId: 'parity-tool' })
  const first = ledger.finalize('success', true)
  const second = ledger.finalize('error', false)
  const report = await first
  return {
    calls, sharedPending: first === second, sharedReport: report === await ledger.finalize('aborted', false),
    status: report.status, delivery: report.delivery, errors: report.errors, counts: report.operationCounts,
    auditFailed: ledger.terminalAuditFailure,
  }
}
