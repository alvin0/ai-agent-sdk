import { runInNewContext } from 'node:vm'
import { expect, it, vi } from 'vitest'
import { isLosslessHistoryClone, isLosslessJsonValue } from '../../../packages/core/src/primitives/json-check.ts'

it('accepts only the captured clone realm for detached history without relaxing public JSON', () => {
  const clone = runInNewContext('(value) => JSON.parse(JSON.stringify(value))') as typeof structuredClone
  const foreign = clone({ seq: 1, event: { kind: 'user', text: 'note' } })
  const history = { version: 1, entries: [foreign] }
  expect(isLosslessJsonValue(history)).toBe(false)
  expect(isLosslessHistoryClone(history, clone)).toBe(false)
  vi.stubGlobal('structuredClone', clone)
  try {
    expect(isLosslessHistoryClone(history, clone)).toBe(true)
    expect(isLosslessJsonValue(history)).toBe(false)
    expect(isLosslessHistoryClone({ history, extra: new Date() }, clone)).toBe(false)
    expect(isLosslessHistoryClone({ history, extra: runInNewContext('({})') }, clone)).toBe(false)
    expect(isLosslessHistoryClone({ history, extra: undefined }, clone)).toBe(false)
    expect(isLosslessHistoryClone(Object.defineProperty(foreign, 'x', { get: () => 1 }), clone)).toBe(false)
  } finally {
    vi.unstubAllGlobals()
  }
})
