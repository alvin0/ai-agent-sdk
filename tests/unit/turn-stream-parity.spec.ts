import { expect, it, vi } from 'vitest'
import { replay, scenarios } from '../fixtures/parity/turn-stream/replay.ts'
import { cases as validationCases, replayValidation } from '../fixtures/parity/turn-stream/validation-replay.ts'
import recording from '../fixtures/parity/turn-stream/typescript.json'
import validationRecording from '../fixtures/parity/turn-stream/validation.json'

it('replays TypeScript stream validation', () => {
  expect(validationCases.map(replayValidation)).toEqual(validationRecording)
})

it.each(scenarios)('replays TypeScript stream admission and deadlines for $name', async scenario => {
  vi.useFakeTimers()
  try {
    expect(await replay(scenario)(async ms => { await vi.advanceTimersByTimeAsync(ms) }))
      .toEqual(recording.find(row => row.name === scenario.name))
  } finally {
    vi.useRealTimers()
  }
})
