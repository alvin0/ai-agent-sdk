import { describe, expect, it } from 'vitest'
import { assertNever } from '../../packages/core/src/primitives/never.ts'
import { releaseOnce } from '../../packages/core/src/primitives/release.ts'
import recording from '../fixtures/parity/primitives/assert-never.json'

describe('leaf primitive parity', () => {
  it.each(recording)('formats unreachable variant $rendered', ({ value, context, message }) => {
    expect(() => assertNever(value as never, context)).toThrow(message)
  })

  it('consumes its disposer before calling it and preserves the thrown value', () => {
    const failure = new Error('disposer')
    let calls = 0
    const release = releaseOnce(() => {
      calls++
      release()
      throw failure
    })
    let thrown: unknown
    try { release() } catch (error) { thrown = error }
    expect(thrown).toBe(failure)
    expect(release()).toBeUndefined()
    expect(calls).toBe(1)
  })
})
