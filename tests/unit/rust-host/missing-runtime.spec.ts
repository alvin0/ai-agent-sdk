import { expect, it, vi } from 'vitest'
import { ModelError, MODEL_ERROR_CODES } from '../../../packages/core/src/errors/model-error.ts'
import * as runtime from '../../../packages/core/src/internal/rust-runtime/index.ts'

it('retains a typed protocol failure when Core is also unavailable', () => {
  const selected = vi.spyOn(runtime, 'getRustRuntime').mockReturnValue(undefined)
  const required = vi.spyOn(runtime, 'requireRustRuntime').mockImplementation(() => {
    throw new Error('missing core')
  })
  try {
    const message = 'protocol requires a native or WASM Rust runtime'
    const code = MODEL_ERROR_CODES.UNSUPPORTED_OPTION
    const error = new ModelError(message, code)
    expect(error).toBeInstanceOf(ModelError)
    expect(error.failure).toEqual({ message, code })
    expect(Object.isFrozen(error.failure)).toBe(true)
    expect(required).not.toHaveBeenCalled()
    expect(() => new ModelError(message, code, { status: 400 })).toThrow('missing core')
  } finally {
    selected.mockRestore()
    required.mockRestore()
  }
})
