import { expect, it } from 'vitest'
import fixtures from '../fixtures/parity/team/roster.json'
import { replayRoster, type Step } from '../fixtures/parity/team/roster-replay.ts'

it.each(fixtures)('replays the TypeScript roster schedule for seed $seed', ({ steps, expected }) => {
  expect(replayRoster(steps as Step[])).toEqual(expected)
})
