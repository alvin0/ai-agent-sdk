import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { create, deferred, GatedTeam } from './team-push-join.fixture.ts'
import recorded from '../fixtures/parity/team/managed-harness.json'
import setupRecorded from '../fixtures/parity/team/managed-spawn-setup.json'

it('replays managed worker admission, closure, and disposal', async () => {
  const team = create(new GatedTeam(['w']), { autoLeadCoordination: false })
  const workers = () => team.workers().map(worker => [worker.name, worker.status])
  const empty = workers()
  const worker = await team.spawn({ name: 'w', task: 'Research w' })
  let duplicate: string | undefined
  try { await team.spawn({ name: 'w', task: 'Follow up' }) }
  catch (error) { duplicate = (error as Error).message }
  const active = workers()
  const closed = await team.closeWorker('w')
  const retained = workers()
  const disposal = team.dispose()
  const sharedDisposal = disposal === team.dispose()
  await disposal
  const actual = { lead: team.leadName, empty, worker: worker.name, active, duplicate, closed, retained, sharedDisposal }
  expect(actual).toEqual(recorded)
})

it('replays setup cancellation and reuses the freed reservation', async () => {
  const admitted = deferred()
  const factory = deferred()
  const names: string[] = []
  const team = create(new GatedTeam(['w']), {
    autoLeadCoordination: false, maxWorkers: 1,
    async workerFactory(request) {
      names.push(request.name)
      if (names.length === 1) {
        admitted.resolve()
        await factory.promise
      }
      return defineAgent({ id: request.name, provider: 'test', model: 'scripted', mode: 'basic', instructions: 'Research.' })
    },
  })
  const controller = new AbortController()
  const abort = Symbol('cancel setup')
  const pending = team.spawn({ name: 'w', task: 'first' }, controller.signal).catch((error: unknown) => error)
  await admitted.promise
  const capacity = await team.spawn({ name: 'other', task: 'blocked' }).catch((error: Error) => error.message)
  controller.abort(abort)
  const preservedReason = await pending === abort
  const afterAbort = team.workers().map(worker => worker.name)
  const retry = await team.spawn({ name: 'w', task: 'retry' })
  factory.resolve()
  await team.dispose()
  const actual = { names, capacity, preservedReason, afterAbort, retry: retry.name }
  expect(actual).toEqual(setupRecorded)
})
