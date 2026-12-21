import { expect, it } from 'vitest'
import fixture from '../../fixtures/parity/composition/queue-scheduler.json'
import { queueSchedulerScenario } from '../../fixtures/parity/composition/queue-scheduler.ts'

it('replays scheduler deadlines, partial acknowledgment, and batch reuse', async () => {
  expect(await queueSchedulerScenario()).toEqual(fixture)
})
