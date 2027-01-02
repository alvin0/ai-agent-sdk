import { describe, expect, it } from 'vitest'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import recording from '../fixtures/parity/stream/windowed-admission.json'

describe('stream admission parity', () => {
  it.each(recording)('replays limits $limits', row => {
    const [events, bytes] = row.limits
    const admission = new (requireRustRuntime().StreamAdmission)(events!, bytes!)
    const names = new Map<unknown, number>()
    function key(value: unknown) {
      const index = names.get(value) ?? names.size
      names.set(value, index)
      return index
    }
    const actual = row.actions.map(([name, value]) => {
      switch (name) {
        case 'check': return admission.check(Number(value))
        case 'close': admission.observe(2, key(value)); return null
        case 'finish': admission.observe(3); return null
        case 'isClosed': return admission.observe(1, key(value)) === 1
        default: throw new Error('Unknown recorded stream operation')
      }
    })
    admission.free?.()
    expect(actual).toEqual(row.results)
  })
})
