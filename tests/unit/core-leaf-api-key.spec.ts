import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { AgentSdkError, INVALID_CREDENTIAL_CODE } from '../../packages/core/src/errors/agent-sdk-error.ts'
import { assertUsableApiKey, normalizeApiKey, type ApiKeyCheck } from '../../packages/core/src/http/api-key.ts'

// The recording includes an unpaired UTF-16 code unit, which the JSON transform rejects.
const recording = JSON.parse(readFileSync(new URL('../fixtures/parity/http/api-key.json', import.meta.url), 'utf8')) as Array<{ raw: string; expected: ApiKeyCheck }>

describe('API key normalization parity', () => {
  it.each(recording)('matches the recorded verdict', ({ raw, expected }) => {
    expect(normalizeApiKey(raw)).toEqual(expected)
    if (expected.ok) {
      expect(assertUsableApiKey(raw, 'example', 'EXAMPLE_API_KEY')).toBe(expected.value)
    } else {
      expect(() => assertUsableApiKey(raw, 'example', 'EXAMPLE_API_KEY')).toThrow(AgentSdkError)
      expect(() => assertUsableApiKey(raw, 'example', 'EXAMPLE_API_KEY')).toThrow(
        expect.objectContaining({ code: INVALID_CREDENTIAL_CODE }),
      )
    }
  })
})
