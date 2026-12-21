import { expect, it } from 'vitest'
import { cases, replayJoin } from '../fixtures/parity/team/join-replay.ts'
import recording from '../fixtures/parity/team/join.json'

it.each(cases)('replays TypeScript managed join behavior for %s', async scenario => {
  expect(await replayJoin(scenario)).toEqual(recording.find(row => row.scenario === scenario))
})
