import { expect, it } from 'vitest'
import {
  DEFAULT_HOOK_TIMEOUT_MS, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT, HOOK_EVENT_NAMES, HOOK_MATCH_FIELD, defineHooks,
} from '../../packages/core/src/agent/hooks/types.ts'
import fixture from '../fixtures/parity/agent-hooks/events.json'

it('preserves the recorded hook names, matcher fields, defaults and input identity', () => {
  const hooks = Object.freeze({ Stop: [] })
  expect(HOOK_EVENT_NAMES).toEqual(fixture.eventNames)
  expect(HOOK_MATCH_FIELD).toEqual(fixture.matchFields)
  expect(Object.keys(HOOK_MATCH_FIELD)).toEqual(Object.keys(fixture.matchFields))
  expect(Object.isFrozen(HOOK_EVENT_NAMES)).toBe(true)
  expect(Object.isFrozen(HOOK_MATCH_FIELD)).toBe(true)
  expect(DEFAULT_HOOK_TIMEOUT_MS).toBe(fixture.timeoutMs)
  expect(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT).toBe(fixture.continuationLimit)
  expect(defineHooks(hooks) === hooks).toBe(fixture.preservesIdentity)
})
