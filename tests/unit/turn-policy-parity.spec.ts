import { expect, it } from 'vitest'
import { replayHook, replayLimits, schedule } from '../fixtures/parity/turn-policy/replay.ts'
import { replayDispatch } from '../fixtures/parity/turn-policy/dispatch.ts'
import dispatch from '../fixtures/parity/turn-policy/dispatch.json' with { type: 'json' }
import recording from '../fixtures/parity/turn-policy/typescript.json' with { type: 'json' }

it('keeps the TypeScript numeric limit results and errors', () => {
  expect(JSON.parse(JSON.stringify(replayLimits()))).toEqual(recording.limits)
})

it.each(schedule(recording.seed))('matches the recorded $kind hook at slot $index', async step => {
  const actual = JSON.parse(JSON.stringify({ ...step, ...await replayHook(step) }))
  expect(actual).toEqual(recording.hooks[step.index])
})

it('matches the seeded TypeScript dispatch plans', () => {
  expect(JSON.parse(JSON.stringify(replayDispatch(dispatch.seed)))).toEqual(dispatch.cases)
})
