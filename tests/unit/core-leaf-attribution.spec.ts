import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { attributionHeaders, userAgent, type AppIdentity } from '../../packages/core/src/http/attribution.ts'

// The recording includes an unpaired UTF-16 code unit, which the JSON transform rejects.
const recording = JSON.parse(readFileSync(new URL('../fixtures/parity/http/attribution.json', import.meta.url), 'utf8')) as Array<{ identity: AppIdentity; default: boolean; userAgent: string; headers: Record<string, string> }>

describe('request attribution parity', () => {
  it.each(recording)('renders $identity.product', row => {
    const identity = row.default ? undefined : row.identity
    expect(userAgent(identity)).toBe(row.userAgent)
    expect(attributionHeaders(identity)).toEqual(row.headers)
  })
})
