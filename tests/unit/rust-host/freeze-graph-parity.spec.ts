import { expect, it } from 'vitest'
import fixture from '../../fixtures/parity/core-internal/freeze-graph.json'
import { recordFreezeGraph } from '../../fixtures/parity/core-internal/freeze-graph.ts'
import { freezeClonedGraph } from '../../../packages/core/src/internal/rust-host/history-freeze.ts'

it('replays the clone freeze order through the host binding', () => {
  expect(recordFreezeGraph()).toEqual(fixture)
})

it('preserves getter keys and thrown values through the host binding', () => {
  const thrown = Symbol('freeze getter')
  const graph = Object.defineProperty({}, '\ud800', {
    enumerable: true,
    get() { throw thrown },
  })
  let failure: unknown
  try { freezeClonedGraph(graph) } catch (error) { failure = error }
  expect(failure).toBe(thrown)
  expect(Object.isFrozen(graph)).toBe(true)
})
