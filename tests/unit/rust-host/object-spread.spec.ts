import { expect, it } from 'vitest'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

const symbol = Symbol('kept')

function traced(log: string[]): object {
  const source = {
    2: 'two', b: 1, 1: 'one', a: 2, [symbol]: 3, ['__proto__']: 4,
    get live() { return 5 },
  }
  Object.defineProperty(source, 'hidden', { value: 6, enumerable: false })
  return new Proxy(source, {
    ownKeys(target) {
      log.push('ownKeys')
      return Reflect.ownKeys(target)
    },
    getOwnPropertyDescriptor(target, key) {
      log.push('descriptor ' + String(key))
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
    get(target, key, receiver) {
      log.push('get ' + String(key))
      return Reflect.get(target, key, receiver)
    },
  })
}

function override(context: object): object {
  const config = { provider: 'p', model: 'm', contextWindow: 100 }
  const args = [config, { context }, {}, undefined]
  const result = requireRustRuntime().coreJsGlue('modelMetadata', ['override', args, {}])
  return (result as { context: object }).context
}

it('copies caller fields in the order and with the reads of an object spread', () => {
  const expectedLog: string[] = []
  const expected = { ...traced(expectedLog), contextWindow: 100 }
  const log: string[] = []
  const copy = override(traced(log))
  expect(log).toEqual(expectedLog)
  expect(Reflect.ownKeys(copy)).toEqual(Reflect.ownKeys(expected))
  expect(Object.getOwnPropertyDescriptors(copy)).toEqual(Object.getOwnPropertyDescriptors(expected))
  expect(Object.getPrototypeOf(copy)).toBe(Object.prototype)
})

it('defines own data fields even with an inherited setter', () => {
  let setters = 0
  Object.defineProperty(Object.prototype, 'inheritedField', {
    configurable: true,
    set() { setters++ },
  })
  try {
    const copy = override({ inheritedField: 7 })
    expect(Object.getOwnPropertyDescriptor(copy, 'inheritedField')?.value).toBe(7)
  } finally {
    Reflect.deleteProperty(Object.prototype, 'inheritedField')
  }
  expect(setters).toBe(0)
})

it('stops at the first field that throws', () => {
  const failure = new Error('getter failed')
  let later = 0
  const context = { get first() { throw failure }, get second() { return later++ } }
  let caught: unknown
  try {
    override(context)
  } catch (error) {
    caught = error
  }
  expect(caught).toBe(failure)
  expect(later).toBe(0)
})
