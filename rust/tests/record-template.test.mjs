import assert from 'node:assert/strict'
import test from 'node:test'
import { cloneRecord, cloneWideRecord, recordTemplate } from '../wasm/src/js_glue/literals.js'

test('template clones own every field before assignment and never share values', () => {
  const names = ['__proto__', 'recordSetter', 'recordReadonly', 'x', '2', '1', 'x', 'y', 'z', 'last']
  const define = Object.defineProperty
  let writes = 0
  try {
    define(Object.prototype, 'recordSetter', { configurable: true, set() { writes++ } })
    define(Object.prototype, 'recordReadonly', { configurable: true, value: 0 })
    Object.defineProperty = () => { throw new Error('live defineProperty') }
    for (let width = 1; width <= names.length; ++width) {
      const keys = names.slice(0, width)
      const shape = recordTemplate(keys)
      const make = values => width <= 8 ? cloneRecord(shape, ...values) : cloneWideRecord(shape, values)
      const values = keys.map(() => ({}))
      const record = make(values)
      const second = make(keys.map(() => undefined))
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
