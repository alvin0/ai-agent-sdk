import { expect, it } from 'vitest'
import fixtures from '../fixtures/parity/team/remote.json'
import { replayRemote } from '../fixtures/parity/team/remote-replay.ts'

it.each(fixtures)('replays remote transport scheduling for seed $seed', async ({ seed, expected }) => {
  expect(await replayRemote(seed)).toEqual(expected)
})
