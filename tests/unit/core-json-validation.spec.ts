import { describe, expect, it, vi } from 'vitest'
import { isJsonValue } from '../../packages/core/src/primitives/json.ts'

import { detachedFrozen } from '../../packages/core/src/primitives/snapshot.ts'

describe('lossless JSON validation', () => {
  it('rejects holes and additional array properties', () => {
    expect(isJsonValue([1, , 3])).toBe(false)
    expect(isJsonValue(Object.assign([1], { extra: 2 }))).toBe(false)
    expect(isJsonValue([1, 2, 3])).toBe(true)
  })

  it('rejects hidden and symbol properties that serialization would discard', () => {
    expect(isJsonValue(Object.defineProperty({}, 'hidden', { value: 1 }))).toBe(false)
    expect(isJsonValue({ [Symbol('fixture')]: 1 })).toBe(false)
    const value = Object.assign(Object.create(null) as Record<string, unknown>, { nested: [true, null] })
    expect(isJsonValue(value)).toBe(true)
  })

  it('reads data descriptors without invoking object or array accessors', () => {
    const get = vi.fn(() => 1)
    const object = Object.defineProperty({}, 'field', { enumerable: true, get })
    const array = Object.defineProperty([1], '0', { enumerable: true, get })
    expect(isJsonValue(object)).toBe(false)
    expect(isJsonValue(array)).toBe(false)
    expect(get).not.toHaveBeenCalled()
  })

  it('contains inspection failures and distinguishes shared references from cycles', () => {
    const unreadable = new Proxy({}, { ownKeys() { throw new Error('fixture inspection failed') } })
    expect(isJsonValue(unreadable)).toBe(false)
    const shared = { value: 1 }
    expect(isJsonValue({ a: shared, b: shared })).toBe(true)
    const cycle: { child?: unknown } = {}
    cycle.child = cycle
    expect(isJsonValue(cycle)).toBe(false)
  })

  it('reads each slot of a proxy once and in depth-first order', () => {
    const reads: string[] = []
    const spy = <T extends object>(name: string, target: T): T => new Proxy(target, {
      ownKeys(owner) { reads.push(name + ' keys'); return Reflect.ownKeys(owner) },
      getPrototypeOf(owner) { reads.push(name + ' prototype'); return Reflect.getPrototypeOf(owner) },
      getOwnPropertyDescriptor(owner, key) {
        reads.push(name + '.' + String(key))
        return Reflect.getOwnPropertyDescriptor(owner, key)
      },
      get(_, key) { throw new Error('Unexpected read of ' + String(key)) },
    })
    const list = spy('list', [spy('item', { x: 1 })])
    expect(isJsonValue(spy('root', { list, text: 'a', last: spy('last', { y: null }) }))).toBe(true)
    expect(reads).toEqual([
      'root prototype', 'root keys', 'root.list', 'root.text', 'root.last',
      'list keys', 'list.length', 'list.0', 'item prototype', 'item keys', 'item.x',
      'last prototype', 'last keys', 'last.y',
    ])
  })

  it('keeps its verdicts after an application replaces built-in methods', () => {
    const { includes } = Array.prototype
    const { isFinite } = Number
    const { has } = Set.prototype
    const invalid = [{ bad: undefined }, { x: Number.NaN }]
    const valid = { list: [{ x: 1 }] }
    let verdicts: boolean[]
    try {
      Object.defineProperty(Array.prototype, 0, { configurable: true, set() {} })
      Array.prototype.includes = () => true
      Number.isFinite = () => true
      Set.prototype.has = () => true
      verdicts = [isJsonValue(invalid[0]), isJsonValue(invalid[1]), isJsonValue(valid)]
    } finally {
      Reflect.deleteProperty(Array.prototype, 0)
      Array.prototype.includes = includes
      Number.isFinite = isFinite
      Set.prototype.has = has
    }
    expect(verdicts).toEqual([false, false, true])
  })

  it('accepts deeply nested JSON and rejects a cycle at the same depth', () => {
    let deep: unknown = { value: 1 }
    for (let depth = 0; depth < 10000; depth++) deep = [deep]
    expect(isJsonValue(deep)).toBe(true)
    const leaf: { child?: unknown } = {}
    let cyclic: unknown = leaf
    for (let depth = 0; depth < 10000; depth++) cyclic = { child: cyclic }
    leaf.child = cyclic
    expect(isJsonValue(cyclic)).toBe(false)
  })
})

it('preserves repeated edges, cycles and host clone semantics', () => {
  const shared = { x: -0, missing: undefined, large: 1n }
  const input: { a: typeof shared; b: typeof shared; self?: unknown } = { a: shared, b: shared }
  input.self = input
  const snapshot = detachedFrozen(input)
  expect(snapshot.self).toBe(snapshot)
  expect(snapshot.a).toBe(snapshot.b)
  expect(snapshot.a).not.toBe(shared)
  expect(Object.isFrozen(snapshot.a)).toBe(true)
  expect(snapshot.a.x).toBe(-0)
  expect(detachedFrozen(snapshot)).toBe(snapshot)
  const date = new Date(0)
  expect(detachedFrozen(date)).not.toBe(date)
  expect(() => detachedFrozen({ fn() {} })).toThrow()
  expect(isJsonValue({ nested: [Number.POSITIVE_INFINITY] })).toBe(false)
  expect(isJsonValue(Object.defineProperty([1], '0', { value: 1, enumerable: false }))).toBe(true)
})
