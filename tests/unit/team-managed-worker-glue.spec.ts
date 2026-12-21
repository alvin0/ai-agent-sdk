import recorded from '../fixtures/parity/team/managed-worker-glue.json'
import { expect, it } from 'vitest'
import { ManagedWorkerExecution } from '../../packages/core/src/agent/team/managed-worker.ts'
import { registerTeamInternals } from '../../packages/core/src/agent/team/team-internal.ts'

async function executeWorker(mode: 'complete' | 'partial' | 'handoff') {
  const trace: unknown[][] = []
  let settle!: () => void
  let release!: () => void
  const settled = new Promise<void>(resolve => { settle = resolve })
  const released = new Promise<void>(resolve => { release = resolve })
  const completion = { refs: ['one'] }
  const report = { label: 'original report' }
  const runtime = {
    request: { name: 'worker' }, status: 'pending', evidence: {}, controller: new AbortController(),
    dependencies: mode === 'handoff' ? [{ request: { name: 'source' }, status: 'completed', result: { text: 'source' } }] : [],
    start() { trace.push(['unhold']) },
    settled, markSettled() { trace.push(['settle']); settle() },
    session: {
      definition: { id: 'worker-agent' }, conversationId: 'worker-session',
      async runPending() {
        trace.push(['run'])
        const reason = mode === 'partial' ? { kind: 'error', failure: { message: 'offline' } } : { kind: 'stop' }
        return { text: 'finding', outcome: { completed: mode === 'complete', reason, completion }, report }
      },
    },
  }
  const team = {
    async sendMessage() { trace.push(['send']); throw Error('mailbox refused') },
    markPending(name: string) { trace.push(['pending', name]) },
    recordOutcome(name: string, outcome: unknown, value?: unknown) { trace.push(['outcome', name, outcome, value === report]) },
  }
  registerTeamInternals(team, { trackSettlement() { trace.push(['track']) } } as never)
  const worker = new ManagedWorkerExecution({
    options: {}, team, signal: new AbortController().signal, workerRuntimes: new Map([['worker', runtime]]),
    leadName: 'lead', observerTimeoutMs: 100, maxDependencyReportBytes: 4096,
    async notifyLead() { trace.push(['notify']) },
    async releaseDependents() { trace.push(['release']); release() },
  } as never)
  await worker.startWorker(runtime as never)
  await released
  const result = (runtime as typeof runtime & { result?: { structured?: unknown } }).result
  return { mode, trace, status: runtime.status, dependencies: runtime.dependencies.length, result: result ?? null,
    structuredIdentity: result?.structured === completion, frozen: result !== undefined && Object.isFrozen(result) }
}

it('replays worker execution, partial evidence, and dependency handoff failure', async () => {
  const actual = [await executeWorker('complete'), await executeWorker('partial'), await executeWorker('handoff')]
  expect(actual).toEqual(recorded)
})
