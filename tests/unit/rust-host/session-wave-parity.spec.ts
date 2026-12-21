import { expect, it } from 'vitest'
import fixture from '../../fixtures/parity/core-internal/session-wave.json'
import {
  agentTraceRecording, busConfigRecording, compositionOptionsRecording, sessionHookRecording, sessionInputRecording,
  sessionMemoryRecording, sessionSkillRecording, turnHookRecording,
} from '../../fixtures/parity/core-internal/session-wave.ts'

it('replays queued input and round boundaries', () => {
  expect(sessionInputRecording()).toEqual(fixture.input)
})

it('replays memory persistence and preserves callback failures', async () => {
  expect(await sessionMemoryRecording()).toEqual(fixture.memory)
})

it('replays the session hook composition and registry', async () => {
  expect(await sessionHookRecording()).toEqual(fixture.hooks)
})

it('replays skill restore and preserves the failure reported to accounting', async () => {
  expect(await sessionSkillRecording()).toEqual(fixture.skills)
})

it('replays bus option validation and retains exporter identity', () => {
  expect(JSON.parse(JSON.stringify(busConfigRecording()))).toEqual(fixture.bus)
})

it('replays the frozen, detached agent trace tree', () => {
  expect(agentTraceRecording()).toEqual(fixture.trace)
})

it('replays option capture with an opaque signal and rejected metadata', () => {
  expect(compositionOptionsRecording()).toEqual(fixture.composition)
})

it('replays turn hook settlement and cancellation with the original abort reason', async () => {
  expect(JSON.parse(JSON.stringify(await turnHookRecording()))).toEqual(fixture.turnHook)
})
