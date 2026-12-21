import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { captureGrantList, captureProgramGrants, programSectionId } from '../../packages/core/src/agent/tool/nested.ts'

const fixture = new URL('../fixtures/parity/tool/nested-grant-glue.json', import.meta.url)

it('checks grant admission, exposure, diagnostics and section IDs', () => {
  const grants = [
    { tool: 'program', allow: ['inspect', { source: 'files' }], maxCalls: 2, exposure: 'code-only' },
    { tool: 'summarize', allow: ['notes'], maxCalls: 1 },
  ]
  const inputs = [
    [{ ...grants[0], maxCalls: 0 }], [{ ...grants[0], exposure: 'hidden' }],
    [grants[0], grants[0]], [{ tool: 'program', allow: ['summarize'], maxCalls: 2 }, grants[1]],
    [{ ...grants[0], unused: undefined }],
  ]
  const errors = inputs.map(input => {
    try {
      captureProgramGrants(input)
      throw new Error('invalid grant accepted')
    } catch (error) {
      if (!(error instanceof TypeError) && !(error instanceof RangeError)) throw error
      return { name: error.name, message: error.message }
    }
  })
  const list = captureGrantList(grants)
  const actual = {
    list, errors, frozen: Object.isFrozen(list) && list.every(Object.isFrozen),
    sections: ['program', 'x🚀', '\ud800'].map(programSectionId),
  }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('preserves opaque names in grant faults after one entry snapshot', () => {
  const tool = 'outer\ud800'
  const child = '\udfffinner'
  const grant = { tool, allow: [child], maxCalls: 1 }
  let reads = 0
  const duplicate = { ...grant, get exposure() { reads++; return 'both' } }
  expect(() => captureProgramGrants([grant, duplicate]))
    .toThrow(new TypeError(`program "${tool}" is granted twice`))
  expect(reads).toBe(1)
  expect(() => captureProgramGrants([grant, { tool: child, allow: [], maxCalls: 1 }]))
    .toThrow(new RangeError(`program "${tool}" may not call program "${child}"`))
})

it('admits the captured grant data as one bounded graph without executing descriptor accessors', () => {
  const grant = { tool: 'program', allow: ['read'], maxCalls: 1 }
  expect(() => captureGrantList([{}])).toThrow(new TypeError('program grant tool must be a non-empty string'))
  const accessor = Object.defineProperty({}, 'source', { get() { throw new Error('executed') } })
  expect(() => captureGrantList([{ ...grant, allow: [accessor] }]))
    .toThrow(new TypeError('Composition metadata must not use accessors'))
  expect(() => captureGrantList([{ ...grant, allow: [{ source: '🧪'.repeat(65) }] }]))
    .toThrow(new TypeError('Invalid bounded composition text'))
  expect(() => captureGrantList([{ ...grant, allow: Array(65).fill('child') }]))
    .toThrow(new TypeError('Composition array exceeds its bound'))
  expect(() => captureGrantList(Array(17).fill(grant)))
    .toThrow(new TypeError('experimentalPrograms must be an array of at most 16 grants'))
  const selector = { source: 'files' }
  const [snapshot] = captureGrantList([{ ...grant, allow: [selector] }])
  selector.source = 'other'
  expect(snapshot?.allow).toEqual([{ source: 'files' }])
  expect(Object.isFrozen(snapshot?.allow[0])).toBe(true)
})
