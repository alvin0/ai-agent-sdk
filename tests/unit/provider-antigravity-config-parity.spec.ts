import { expect, it } from 'vitest'
import {
  ANTIGRAVITY_AUTHORIZATION_URL,
  ANTIGRAVITY_BASE_URL,
  ANTIGRAVITY_BROWSER_CALLBACK_PATH,
  ANTIGRAVITY_BROWSER_CALLBACK_PORT,
  ANTIGRAVITY_SCOPES,
  ANTIGRAVITY_TOKEN_URL,
  ANTIGRAVITY_USER_AGENT,
} from '@alvin0/ai-agent-sdk-provider-antigravity'
import fixture from '../fixtures/parity/provider-antigravity/config.json'

it('publishes the recorded Antigravity configuration constants', () => {
  expect({
    ANTIGRAVITY_AUTHORIZATION_URL,
    ANTIGRAVITY_BASE_URL,
    ANTIGRAVITY_BROWSER_CALLBACK_PATH,
    ANTIGRAVITY_BROWSER_CALLBACK_PORT,
    ANTIGRAVITY_SCOPES,
    ANTIGRAVITY_TOKEN_URL,
    ANTIGRAVITY_USER_AGENT,
  }).toEqual(fixture)
  expect(Object.isFrozen(ANTIGRAVITY_SCOPES)).toBe(true)
})
