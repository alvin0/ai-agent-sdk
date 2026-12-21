import { describe, expect, it } from 'vitest'
import { StreamAdmission } from '../../packages/core/src/stream/admission.ts'
import recording from '../fixtures/parity/stream/windowed-admission.json'

describe('windowed stream admission parity', () => {
  it.each(recording)('replays limits $limits', row => {
    const [events, bytes] = row.limits
    const admission = new StreamAdmission(events!, bytes!)
    const actual = row.actions.map(([name, value]) => {
      switch (name) {
        case 'check': return admission.check(Number(value))
        case 'close': admission.close(value); return null
        case 'finish': admission.finish(); return null
        case 'isClosed': return admission.isClosed(value)
        default: throw new Error('Unknown recorded stream operation')
      }
    })
    admission.dispose()
    expect(actual).toEqual(row.results)
  })
})
