import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { execute, fixture } from './helpers/team-batch-fixture.ts'

const recording = new URL('../fixtures/parity/team/managed-schedules.json', import.meta.url)

it('replays seeded admission, cancellation, and FIFO settlement', async () => {
  const traces = []
  for (const seed of [17, 41, 97]) {
    const { adapter, team } = fixture({ maxWorkers: 1, maxQueued: 4, autoLeadCoordination: false })
    const names = Array.from({ length: 4 }, (_, index) => 'worker-' + (seed + index))
    const tasks = names.map(name => ({ name, task: 'Inspect ' + name, item_id: 'item-' + name }))
    const admitted = await execute(team, 'spawn_agents', { tasks: tasks.slice(0, 2) })
    const controller = new AbortController()
    const cancelled = execute(team, 'spawn_agents', { tasks: tasks.slice(2, 3), join: true }, controller.signal)
    const tail = await execute(team, 'spawn_agents', { tasks: tasks.slice(3) })
    controller.abort(new Error('seeded cancellation'))
    const stopped = await cancelled
    for (const name of [names[0]!, names[1]!, names[3]!]) {
      await vi.waitFor(() => expect(adapter.finishes.has(name)).toBe(true), { interval: 1 })
      adapter.finishes.get(name)!.resolve()
    }
    await team.whenQuiet()
    traces.push({ seed, names, admitted: admitted.workers, stopped: stopped.coverage, tail: tail.coverage,
      started: [...adapter.workers.keys()] })
  }
  expect(traces).toEqual(JSON.parse(readFileSync(recording, 'utf8')))
})

const closeRecording = new URL('../fixtures/parity/team/managed-close.json', import.meta.url)

it('replays a close after a report arrives during cancellation', async () => {
  const { closeManagedWorker } = await import('../../packages/core/src/agent/team/managed-close.ts')
  const { registerTeamInternals } = await import('../../packages/core/src/agent/team/team-internal.ts')
  const trace: string[] = []
  const controller = new AbortController()
  const runtime = { request: { name: 'worker', writes: [] }, status: 'running', dependencies: [],
    evidence: {}, controller, session: { isRunning: false }, settled: Promise.resolve(),
    markSettled: () => trace.push('settle'), result: undefined as { text: string } | undefined }
  controller.signal.addEventListener('abort', () => { trace.push('abort') }, { once: true })
  const team = {
    async cancel() { trace.push('cancel'); runtime.result = { text: 'close boundary' } },
    releaseSlot() { trace.push('slot') },
    recordOutcome(_name: string, outcome: { status: string; text: string }) {
      trace.push(outcome.status + '/' + outcome.text)
    },
    detach() { trace.push('detach') },
  }
  registerTeamInternals(team, team as never)
  const previous = await closeManagedWorker(runtime as never, new Error('close'), {
    closeTimeoutMs: 1000, team, workerRuntimes: new Map([['worker', runtime]]),
    scheduling: { workerHasWork: () => false, async releaseDependents() { trace.push('dependents') } },
  } as never)
  const result = { previous, status: runtime.status, trace }
  expect(result).toEqual(JSON.parse(readFileSync(closeRecording, 'utf8')))
})

it('keeps generated worker names local to each managed team on a shared roster', async () => {
  const first = fixture({ autoLeadCoordination: false }).team
  const worker = await first.spawn({ task: 'Inspect the first item' })
  expect(worker.name).toBe('worker_1')
  await first.closeWorker(worker.name)
  await first.dispose()
  first.team.detach('lead')

  const second = fixture({ team: first.team, leadName: 'second-lead', autoLeadCoordination: false }).team
  const next = await second.spawn({ task: 'Inspect the second item' })
  expect(next.name).toBe('worker_1')
  await second.closeWorker(next.name)
})
