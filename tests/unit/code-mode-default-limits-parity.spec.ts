import { expect, it } from 'vitest'
import { DEFAULT_CODE_MODE_LIMITS, resolveCodeModeLimits } from '@alvin0/ai-agent-sdk-code-mode'
import limits from '../fixtures/parity/code-mode/default-limits.json'

it('matches the recorded code-mode defaults in the public constant and runtime', () => {
  expect(DEFAULT_CODE_MODE_LIMITS).toEqual(limits)
  expect(Object.isFrozen(DEFAULT_CODE_MODE_LIMITS)).toBe(true)
  expect(resolveCodeModeLimits()).toEqual(limits)
})
