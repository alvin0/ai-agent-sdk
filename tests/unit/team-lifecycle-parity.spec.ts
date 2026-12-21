import { expect, it } from 'vitest'
import { agentPolicy } from '../../packages/core/src/internal/rust-host/agent-policy.ts'
import { requireTeamRuntime } from '../../packages/core/src/agent/team/team-runtime.ts'
import { ManagedWorkerExecution } from '../../packages/core/src/agent/team/managed-worker.ts'
import { registerTeamInternals, type TeamInternals } from '../../packages/core/src/agent/team/team-internal.ts'
import fixtures from '../fixtures/parity/team/lifecycle.json'

it.each(fixtures.progress)('replays TypeScript progress report admission for $input', ({ input, expected }) => {
  const facts = input as Partial<Record<'settled' | 'busy' | 'stalled' | 'delivery' | 'replaced' | 'maxed', boolean>>
    & { expired?: string }
  const trace: string[] = []
  const schedule = {
    intervalMs: 10, admitted: facts.stalled ? -1e9 : performance.now(),
    retry: { delivered: () => trace.push('retry') },
    reportsSent: facts.maxed ? 4 : 0, owner: { budget: { reportsSent: 0 } },
  }
  const host = {
    expired() { trace.push('expired'); return facts.expired },
    checkSettled() { trace.push('settled'); return facts.settled },
    targets() { trace.push('targets'); return ['worker'] },
    host: { busy() { trace.push('busy'); return facts.busy } },
    limits: { stalledIntervals: 3, stallFloorMs: 1000, maxReports: 5 },
    current: schedule as typeof schedule | undefined,
    lastActivity: facts.stalled ? -1e9 : performance.now(),
    deliver() { trace.push('deliver'); if (facts.replaced) this.current = undefined; return facts.delivery ?? true },
    activity: new Map(),
    stop(reason: string) { trace.push('stop:' + reason) },
  }
  let error: string | null = null
  try {
    // Replay the same lazy host reads through the binding now that report admission lives in Rust.
    agentPolicy('teamProgressReport', null, (effect, value) => {
      switch (effect) {
        case 'expired': return host.expired()
        case 'settled': return host.checkSettled()
        case 'action': {
          host.targets()
          const busy = Boolean(host.host.busy())
          const elapsed = performance.now() - Math.max(schedule.admitted, host.lastActivity)
          const threshold = Math.max(host.limits.stalledIntervals * schedule.intervalMs, host.limits.stallFloorMs)
          return requireTeamRuntime().teamProgressReportAction(busy, elapsed, threshold)
        }
        case 'deliver': return host.deliver()
        case 'current': return host.current === schedule
        case 'record': schedule.retry.delivered(); schedule.reportsSent++; return
        case 'maxed': return schedule.reportsSent >= host.limits.maxReports
        case 'stop': return host.stop(value as string)
      }
    })
  } catch (cause) {
    error = (cause as Error).message
  }
  expect({ trace, count: schedule.reportsSent, error }).toEqual(expected)
})

it.each(fixtures.workers)('replays TypeScript worker start admission for $input', ({ input, expected }) => {
  const facts = input as Partial<Record<'owns' | 'closing' | 'aborted' | 'stale', boolean>> & { status: string }
  const trace: string[] = []
  let status = facts.status
  const runtime = {
    get status() { trace.push('status'); return status },
    set status(value) { trace.push('status:' + value); status = value },
    request: { name: 'worker' },
    get inputOwnsSettlement() { trace.push('owns'); return facts.owns },
    get closing() { trace.push('closing'); return facts.closing },
    start() { trace.push('start') },
    controller: new AbortController(),
    settled: Promise.resolve(),
    session: { runPending() { trace.push('run'); return Promise.resolve() } },
  }
  const team = { markPending() { trace.push('unhold') } }
  registerTeamInternals(team, { trackSettlement() {} } as unknown as TeamInternals)
  const host = {
    options: {}, signal: { get aborted() { trace.push('aborted'); return facts.aborted } },
    workerRuntimes: { get() { trace.push('registered'); return facts.stale ? undefined : runtime } },
    team,
  }
  const execution = new ManagedWorkerExecution(host as unknown as ConstructorParameters<typeof ManagedWorkerExecution>[0])
  Reflect.set(execution, 'followWorker', () => trace.push('watch'))
  Reflect.apply(Reflect.get(execution, 'beginWorker'), execution, [runtime])
  expect(trace).toEqual(expected)
})
