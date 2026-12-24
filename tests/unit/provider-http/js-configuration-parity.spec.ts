import { readFileSync } from 'node:fs'
import { AgentSdkError } from '@alvin0/ai-agent-sdk-core/provider'
import { expect, it } from 'vitest'
import { boundedIdentifier, capturedMethod } from '../../../packages/provider-http/src/common/data.ts'
import { mergeHeaderLayers } from '../../../packages/provider-http/src/transport/header-layers.ts'
import { resolveDialect, type WireProtocol } from '../../../packages/provider-http/src/protocol/protocol.ts'
import { snapshotJsonObject } from '../../../packages/provider-http/src/common/json-snapshot.ts'

const fixture = new URL('../../fixtures/parity/provider-http/js-configuration.json', import.meta.url)
const operations = { identifier: boundedIdentifier, mergeHeaders: mergeHeaderLayers, snapshotJson: snapshotJsonObject }
interface Record {
  operation: keyof typeof operations
  input: never[]
  output?: unknown
  error?: { type: string; message: string; code?: string }
}

it.each(JSON.parse(readFileSync(fixture, 'utf8')) as Record[])('replays $operation configuration facts', ({ operation, input, output, error }) => {
  const run = () => (operations[operation] as (...args: never[]) => unknown)(...input)
  if (error === undefined) {
    expect(JSON.parse(JSON.stringify(run()))).toEqual(output)
    return
  }
  const errorClass = error.type === 'AgentSdkError' ? AgentSdkError : TypeError
  expect(run).toThrow(errorClass)
  expect(run).toThrow(error.message)
  if (error.code !== undefined) expect(run).toThrow(expect.objectContaining({ code: error.code }))
})

it('captures the original method receiver without reading callable metadata', () => {
  const reason = Symbol('caller error')
  const source = {
    endpointPath: new Proxy(function (this: { path: string }, request: unknown) {
      if (request === reason) throw reason
      return this.path
    }, {
      get(target, key, receiver) {
        if (key === 'length' || key === 'name') throw new Error('Unexpected callable metadata read')
        return Reflect.get(target, key, receiver)
      },
    }),
    path: '/fixture',
  }
  const method = capturedMethod<[unknown], string>(source, 'endpointPath')
  source.path = '/changed'
  expect(method(null)).toBe('/changed')
  let caught: unknown
  try { method(reason) } catch (error) { caught = error }
  expect(caught).toBe(reason)
})

it('copies dialect getters in order and preserves own prototype keys and symbols', () => {
  const marker = Symbol('provider extension')
  const payload = {}
  const reads: string[] = []
  const defaults = {
    get mode() { reads.push('mode'); return 'default' },
    get next() { reads.push('next'); return 'retained' },
    [marker]: payload,
    ['__proto__']: payload,
  }
  const protocol = { defaultDialect: defaults } as WireProtocol<typeof defaults>
  const resolved = resolveDialect(protocol, { mode: 'override' })
  expect(reads).toEqual(['mode', 'next'])
  expect(resolved.mode).toBe('override')
  expect(resolved.next).toBe('retained')
  expect(resolved[marker]).toBe(payload)
  expect(Object.getOwnPropertyDescriptor(resolved, '__proto__')?.value).toBe(payload)
  expect(Object.getPrototypeOf(resolved)).toBe(Object.prototype)
  expect(Object.isFrozen(resolved)).toBe(true)
})
