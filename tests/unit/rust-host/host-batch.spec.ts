import { expect, it } from 'vitest'
import { hostBatch } from '../../../packages/core/src/internal/rust-host/host-batch.ts'

it('keeps the register file local while getters reenter the numeric capture', () => {
  const object = Object.freeze({})
  const input = {
    a: -0, b: Infinity, c: object,
    get d() {
      const nested = hostBatch.fields({ a: 32 }, 'a')
      expect(new Float64Array(nested.facts.buffer, 0, 1)[0]).toBe(32)
      return true
    },
    e: null, f: '\ud800',
  }
  const { facts, registers } = hostBatch.fields(input, 'a b c d e f g')
  const numbers = new Float64Array(facts.buffer, 0, 7)
  expect(Object.is(numbers[0], -0)).toBe(true)
  expect(numbers[1]).toBe(Infinity)
  expect([...facts.slice(56)]).toEqual([5, 5, 4, 3, 1, 8, 0])
  expect(registers[2]).toBe(object)
  expect(registers[5]).toBe('\ud800')
})

it('stops at a throwing getter unless Rust requested independent probes', () => {
  const order: string[] = []
  const source = new Proxy({}, { get(_object, name) {
    order.push(String(name))
    if (name === 'stop') throw new Error('stop')
    return false
  } })
  expect(() => hostBatch.fields(source, 'one stop three')).toThrow('stop')
  expect(order.splice(0)).toEqual(['one', 'stop'])
  expect([...hostBatch.probes(source, 'one stop three').facts.slice(24)]).toEqual([2, 7, 2])
  expect(order).toEqual(['one', 'stop', 'three'])
})

it('grows the numeric page past 28 keys and captures each field exactly once', () => {
  const names = Array.from({ length: 65 }, (_, i) => String(i))
  const reads: string[] = []
  const input = new Proxy({}, { get(_, key) {
    reads.push(String(key))
    return Number(key) + 0.5
  } })
  const { facts, registers } = hostBatch.fields(input, names.join(' '))
  expect(facts.byteLength).toBe(9 * names.length)
  expect([...new Float64Array(facts.buffer, facts.byteOffset, names.length)]).toEqual(registers)
  expect([...facts.slice(8 * names.length)]).toEqual(names.map(() => 5))
  expect(reads).toEqual(names)
  expect(hostBatch).not.toHaveProperty('project')
})

it('retains each thrown value in its probe slot including undefined and numeric throws', () => {
  const error = new Error('original')
  const input = {
    get first() { throw error },
    get second() { throw undefined },
    get third() { throw 1 },
    last: error,
  }
  const { facts, registers } = hostBatch.probes(input, 'first second third last')
  expect([...facts.slice(32)]).toEqual([7, 7, 7, 4])
  expect(registers[0]).toBe(error)
  expect(registers[1]).toBeUndefined()
  expect(registers[2]).toBe(1)
  expect(registers[3]).toBe(error)
  let caught: unknown
  try { hostBatch.fields(input, 'first') } catch (cause) { caught = cause }
  expect(caught).toBe(error)
})
