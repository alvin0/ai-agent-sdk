import { expect, it } from 'vitest'
import { replayTeamScheduling } from '../fixtures/parity/team/scheduling-glue-replay.ts'
import expected from '../fixtures/parity/team/scheduling-glue.json'

it('replays managed dependencies, write claims, and sequential release', async () => {
  expect(await replayTeamScheduling()).toEqual(expected)
})
