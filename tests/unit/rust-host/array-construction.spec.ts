import { expect, it } from 'vitest'
import { requireRustRuntime, rustRuntimeBackend } from '../../../packages/core/src/internal/rust-runtime/index.ts'

it.each([0, 4, 5, 1_000, 200_000])('constructs %i own array elements without spreading the input', length => {
  const runtime = requireRustRuntime()
  const indexes = Array.from({ length }, (_, index) => index + 1)
  const args = ['truncatedIndexes', [indexes, Array<boolean>(length).fill(true)], {}]
  const push = Array.prototype.push
  const key = String(Math.min(4, Math.max(0, length - 1)))
  const prior = Object.getOwnPropertyDescriptor(Array.prototype, key)
  let pushes = 0
  let setters = 0
  let result: number[]
  try {
    Array.prototype.push = function (...items: unknown[]) {
      pushes++
      return Reflect.apply(push, this, items)
    }
    Object.defineProperty(Array.prototype, key, {
      configurable: true,
      set(value: unknown) {
        setters++
        // N-API uses ordinary Set. Forward it so we can check the full result there too.
        Object.defineProperty(this, key, { value, writable: true, enumerable: true, configurable: true })
      },
    })
    result = runtime.coreJsGlue('coreSurface', args) as number[]
  } finally {
    if (prior) Object.defineProperty(Array.prototype, key, prior)
    else Reflect.deleteProperty(Array.prototype, key)
    Array.prototype.push = push
  }
  expect(pushes).toBe(0)
  if (rustRuntimeBackend() === 'wasm') expect(setters).toBe(0)
  expect(result).toHaveLength(length)
  expect(indexes.every((value, i) => Object.hasOwn(result, i) && result[i] === value)).toBe(true)
})
