import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import * as replay from '../fixtures/parity/agent-continuation/replay.ts'
import type Recording from '../fixtures/parity/agent-continuation/typescript.json'
import * as controls from '../fixtures/parity/agent-continuation/control-replay.ts'
import controlRecording from '../fixtures/parity/agent-continuation/controls.json'
import { replayFinal, scenarios } from '../fixtures/parity/agent-continuation/final-replay.ts'
import finalRecording from '../fixtures/parity/agent-continuation/final.json'

// JSON.parse preserves a lone surrogate captured at the UTF-16 preview boundary.
const recording = JSON.parse(readFileSync(
  new URL('../fixtures/parity/agent-continuation/typescript.json', import.meta.url), 'utf8',
)) as typeof Recording

it('replays request projection, summaries and finish precedence', () => {
  expect(replay.replayProjection()).toEqual(recording.projection)
  expect(replay.replayRequestSummary()).toEqual(recording.summary)
  expect(replay.replayFinish()).toEqual(recording.finish)
})

it('replays deep-mode draft reconciliation and invalidation', () => {
  expect(replay.replayDraft()).toEqual(recording.draft)
  expect(replay.replaySteering()).toEqual(recording.steering)
})

it('replays managed-worker queue, spawn and settlement effects', async () => {
  expect(replay.replayQueue()).toEqual(recording.queue)
  expect(await Promise.all(recording.workers.map(({ scenario }) => replay.replayWorker(scenario)))).toEqual(recording.workers)
  expect(await Promise.all(recording.spawns.map(({ scenario }) => replay.replaySpawn(scenario)))).toEqual(recording.spawns)
})

it('replays controller prompts, schemas, and input validation', async () => {
  expect(controls.replayControls()).toEqual(controlRecording.text)
  expect(controls.replayUserInput()).toEqual(controlRecording.input)
  expect(controls.replayDepth()).toEqual(controlRecording.depth)
  expect(await controls.replayTeamValidation()).toEqual(controlRecording.team)
})

it.each(scenarios)('replays final round %s', async scenario => {
  expect(await replayFinal(scenario)).toEqual(finalRecording.find(row => row.scenario === scenario))
})
