import { expect, it } from 'vitest'
import { replayTeamResults } from '../fixtures/parity/team/results-glue-replay.ts'
import expected from '../fixtures/parity/team/results-glue.json'

it('replays compact outcomes, cancelled captures, and archived claims', async () => {
  expect(await replayTeamResults()).toEqual(expected)
})
