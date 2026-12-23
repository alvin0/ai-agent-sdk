import assert from 'node:assert/strict'
import test from 'node:test'
import {
  cloneRecord, cloneWideRecord, extendWideRecord, recordTemplate, valueList,
} from '../wasm/src/js_glue/literals.js'

// Pass the values as the Rust caller does: sixteen for each crossing.
function make(shape, values) {
  if (values.length <= 8) return cloneRecord(shape, ...values)
  let record = cloneWideRecord(shape, ...values.slice(0, 16))
  for (let start = 16; start < values.length; start += 16) {
    record = extendWideRecord(record, shape, start, ...values.slice(start, start + 16))
  }
  return record
}

test('template clones own every field before assignment and never share values', () => {
  const names = ['__proto__', 'recordSetter', 'recordReadonly', 'x', '2', '1', 'x', 'y', 'z', 'last',
    ...Array.from({ length: 30 }, (_, i) => 'field' + i)]
  const define = Object.defineProperty
  let writes = 0
  try {
    define(Object.prototype, 'recordSetter', { configurable: true, set() { writes++ } })
    define(Object.prototype, 'recordReadonly', { configurable: true, value: 0 })
    Object.defineProperty = () => { throw new Error('live defineProperty') }
    for (let width = 1; width <= names.length; ++width) {
      const keys = names.slice(0, width)
      const shape = recordTemplate(keys)
      const values = keys.map(() => ({}))
      const record = make(shape, values)
      const second = make(shape, keys.map(() => undefined))
      const expected = Object.fromEntries(keys.map((key, i) => [key, values[i]]))
      assert.deepEqual(Reflect.ownKeys(record), Reflect.ownKeys(expected))
      assert.equal(Object.getPrototypeOf(record), Object.prototype)
      for (const key of keys) {
        assert.equal(record[key], expected[key])
        assert.deepEqual(Object.getOwnPropertyDescriptor(second, key), {
          value: undefined, enumerable: true, configurable: true, writable: true,
        })
      }
    }
    assert.equal(writes, 0)
  } finally {
    Object.defineProperty = define
    delete Object.prototype.recordSetter
    delete Object.prototype.recordReadonly
  }
})

test('value lists own every element with inherited index setters', () => {
  const setter = { configurable: true, set() { throw new Error('inherited setter') } }
  try {
    for (let index = 0; index < 40; ++index) Object.defineProperty(Array.prototype, index, setter)
    for (let width = 1; width <= 40; ++width) {
      const source = Uint8Array.from({ length: width }, (_, i) => i)
      let list
      for (let start = 0; start < width; start += 16) {
        const group = source.subarray(start, start + 16)
        list = valueList(list, group.length, ...group)
      }
      assert.equal(list.length, width)
      for (let i = 0; i < width; ++i) {
        const slot = Object.getOwnPropertyDescriptor(list, i)
        if (slot?.value !== i || !slot.enumerable || !slot.writable || !slot.configurable) throw new Error('slot ' + i)
      }
    }
  } finally {
    for (let index = 0; index < 40; ++index) delete Array.prototype[index]
  }
})
