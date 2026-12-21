import { expect, it } from 'vitest'
import { replayTeamInput } from '../fixtures/parity/team/input-glue-replay.ts'
import expected from '../fixtures/parity/team/input-glue.json'

it('replays worker input admission, delivery, and settlement', async () => {
  expect(await replayTeamInput()).toEqual(expected)
})
