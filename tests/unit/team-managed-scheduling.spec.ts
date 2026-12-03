import { describe, expect, it, vi } from 'vitest'
import { execute, fixture } from './helpers/team-batch-fixture.ts'

describe('managed scheduling across mixed completions', () => {
  it('cancels a middle batch reservation without skipping either surviving queue entry', async () => {
    const { adapter, team } = fixture({ maxWorkers: 1, maxQueued: 3, autoLeadCoordination: false })
    const item = (name: string) => ({ name, task: 'Inspect ' + name, item_id: 'coverage-' + name })
    await execute(team, 'spawn_agents', { tasks: [item('a'), item('b')] })
    const controller = new AbortController()
    const middle = execute(team, 'spawn_agents', { tasks: [item('c')], join: true }, controller.signal)
    const tail = await execute(team, 'spawn_agents', { tasks: [item('d')] })
    expect(tail.coverage.pending).toEqual(['coverage-d'])
    controller.abort(new Error('stop middle reservation'))
    expect((await middle).coverage).toEqual({ completed: 0, failed: [], pending: [], deficit: ['coverage-c'] })
    for (const [name, count] of [['a', 1], ['b', 2], ['d', 3]] as const) {
      await vi.waitFor(() => expect(adapter.workers.size).toBe(count))
      expect([...adapter.workers.keys()].at(-1)).toBe(name)
      adapter.finishes.get(name)!.resolve()
    }
    await team.whenQuiet()
    expect([...adapter.workers.keys()]).toEqual(['a', 'b', 'd'])
  })

  it('releases ready dependents in roster order and leaves a closed dependent out', async () => {
    const { adapter, team } = fixture({ maxWorkers: 4, autoLeadCoordination: false })
    await team.spawn({ name: 'producer', task: 'Produce shared evidence.' })
    await vi.waitFor(() => expect(adapter.workers.has('producer')).toBe(true))
    for (const name of ['first', 'closed', 'last']) {
      const worker = await team.spawn({ name, task: 'Read evidence.', dependsOn: ['producer'] })
      expect(worker.status).toBe('pending')
    }
    await team.closeWorker('closed')
    adapter.finishes.get('producer')!.resolve()
    await vi.waitFor(() => expect(adapter.workers.has('last')).toBe(true))
    expect([...adapter.workers.keys()]).toEqual(['producer', 'first', 'last'])
    adapter.finishes.get('first')!.resolve()
    adapter.finishes.get('last')!.resolve()
    await team.whenQuiet()
  })
})
