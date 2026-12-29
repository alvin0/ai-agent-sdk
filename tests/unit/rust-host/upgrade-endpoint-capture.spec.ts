import { expect, it } from 'vitest'
import { endpointHeaders } from '@alvin0/ai-agent-sdk-provider-http'

it('rejects reserved defaults before inspecting the custom endpoint headers', () => {
  const trace: string[] = []
  const custom = new Proxy({}, {
    ownKeys() {
      trace.push('keys')
      throw new Error('caller headers accessed')
    },
  })
  expect(() => endpointHeaders(custom, { Authorization: 'offline' })).toThrow(expect.objectContaining({
    code: 'HTTP_HEADER_RESERVED',
    message: 'Credential headers must be supplied by auth',
  }))
  expect(trace).toEqual([])
})

it('captures defaults once and obtains fresh headers from an unbound callback on every call', () => {
  const defaults = { 'X-SDK': 'first' }
  const trace: unknown[] = []
  const next = endpointHeaders(function (this: unknown, ctx) {
    trace.push(this, ctx)
    return { 'X-Provider': ctx.provider }
  }, defaults)
  defaults['X-SDK'] = 'changed'
  const east = { provider: 'east' }, west = { provider: 'west' }
  const first = next(east)
  expect(next(west)).toEqual({ 'x-sdk': 'first', 'x-provider': 'west' })
  expect(first).toEqual({ 'x-sdk': 'first', 'x-provider': 'east' })
  expect(Object.isFrozen(first)).toBe(true)
  expect(trace).toEqual([undefined, east, undefined, west])
  expect(trace[1]).toBe(east)
  expect(trace[3]).toBe(west)
})
