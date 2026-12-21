import { expect, it } from 'vitest'
import { cases, replayWake } from '../fixtures/parity/team/wake-replay.ts'
import recording from '../fixtures/parity/team/wake.json'

it.each(cases)('replays TypeScript local member wake behavior for %s', async scenario => {
  expect(await replayWake(scenario)).toEqual(recording.find(row => row.scenario === scenario))
})
