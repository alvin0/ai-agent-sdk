import { expect, it } from 'vitest'
import { replaySchedule, seeds } from '../fixtures/parity/loop-schedule/replay.ts'
import fixtures from '../fixtures/parity/loop-schedule/typescript.json'

it('replays seeded TypeScript tool schedules', async () => {
  const recorded = await Promise.all(seeds.map(replaySchedule))
  expect(recorded).toEqual(fixtures)
})
