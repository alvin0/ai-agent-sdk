import { expect, it, vi } from 'vitest'
import { defineWireProtocol } from '../../../packages/provider-http/src/index.ts'

function capture<T extends object>(defaultDialect: T) {
  return defineWireProtocol({
    id: 'protocol-admission',
    defaultDialect,
    endpointPath: () => '/stream',
    serialize: () => ({}),
    async *translate(events) {
      for await (const _event of events) yield { type: 'finish' as const, reason: { kind: 'stop' as const } }
    },
  }).defaultDialect
}

it('captures a detached, recursively frozen dialect at each definition', () => {
  const source = { nested: [{ label: 'first' }] }
  const first = capture(source)
  source.nested[0]!.label = 'second'
  const second = capture(source)
  expect(first).toEqual({ nested: [{ label: 'first' }] })
  expect(second).toEqual(source)
  for (const snapshot of [first, second]) {
    expect(Object.getPrototypeOf(snapshot)).toBeNull()
    expect(Object.getPrototypeOf(snapshot.nested[0]!)).toBeNull()
    expect(Array.isArray(snapshot.nested)).toBe(true)
    expect(Object.isFrozen(snapshot)).toBe(true)
    expect(Object.isFrozen(snapshot.nested)).toBe(true)
    expect(Object.isFrozen(snapshot.nested[0])).toBe(true)
  }
})

it('never executes accessors or serialization hooks during dialect admission', () => {
  const read = vi.fn(() => 'not data')
  for (const name of ['toJSON', 'other']) {
    const child = Object.defineProperty({}, name, { enumerable: true, get: read })
    expect(() => capture({ child })).toThrow(/accessor/)
  }
  expect(() => capture({ toJSON: read })).toThrow(/unsupported/)
  expect(read).not.toHaveBeenCalled()
})

it('keeps structural and identity checks on the ordered dialect path', () => {
  const shared = { value: -0 }
  const result = capture({ first: shared, second: shared })
  expect(result.first).not.toBe(result.second)
  expect(Object.is(result.first.value, -0)).toBe(true)
  expect(() => capture({ field: [undefined] })).toThrow(/unsupported/)
  expect(() => capture({ ['a'.repeat(1025)]: true })).toThrow(/key/)
  expect(() => capture({ field: Array(4097).fill(true) })).toThrow(/bound/)
})
