import { expect, it } from 'vitest'
import { planEmbeddingBatches } from '../../../packages/core/src/composition/embedding/planner.ts'
import { estimateTokens } from '../../../packages/core/src/embedding/limits.ts'
import type { EmbeddingItem } from '../../../packages/core/src/embedding/request.ts'

function item(index: number, text: string): EmbeddingItem {
  return { index, contentParts: [{ type: 'text', text }] }
}

it('keeps estimator exceptions, lookahead and iterator teardown in host order', () => {
  const calls: string[] = []
  const failure = new Error('estimator failure')
  function* source() {
    try {
      for (const [index, text] of ['first', 'lookahead', 'fail', 'unused'].entries()) {
        calls.push(`pull:${text}`)
        yield item(index, text)
      }
    } finally {
      calls.push('close')
    }
  }
  const plans = planEmbeddingBatches(source(), {
    maxItems: 1, maxTokens: 40, maxBytes: 40,
    estimateTokens(text) {
      calls.push(`measure:${text}`)
      if (text === 'fail') throw failure
      return 1
    },
  })

  expect(calls).toEqual([])
  expect(plans.next().value).toEqual({ batchIndex: 0, items: [item(0, 'first')], estimatedTokens: 1, bytes: 5 })
  expect(calls).toEqual(['pull:first', 'measure:first', 'pull:lookahead', 'measure:lookahead'])
  try {
    plans.next()
    throw new Error('estimator did not throw')
  } catch (error) {
    expect(error).toBe(failure)
  }
  expect(calls).toEqual([
    'pull:first', 'measure:first', 'pull:lookahead', 'measure:lookahead', 'pull:fail', 'measure:fail', 'close',
  ])
})

it('closes a partially consumed source without pulling past the one lookahead', () => {
  let pulled = 0
  let closed = false
  function* source() {
    try {
      while (pulled < 20) yield item(pulled++, 'x☃\ud800')
    } finally {
      closed = true
    }
  }
  const plans = planEmbeddingBatches(source(), { maxItems: 1, maxTokens: 1, maxBytes: 1, estimateTokens })
  expect(plans.next().value).toEqual({
    batchIndex: 0, items: [item(0, 'x☃\ud800')], estimatedTokens: 2, bytes: 7,
  })
  plans.return(undefined)
  expect(pulled).toBe(2)
  expect(closed).toBe(true)
})

it('preserves buffered totals and the single lookahead when an estimate becomes fractional', () => {
  const calls: string[] = []
  function* source() {
    for (const [index, text] of ['first', 'second', 'fraction', 'last'].entries()) {
      calls.push(`pull:${text}`)
      yield item(index, text)
    }
  }
  const plans = planEmbeddingBatches(source(), {
    maxItems: 4, maxTokens: 5, maxBytes: 40,
    estimateTokens(text) {
      calls.push(`measure:${text}`)
      return text === 'fraction' ? 1.5 : 2
    },
  })

  expect(plans.next().value).toEqual({
    batchIndex: 0, items: [item(0, 'first'), item(1, 'second')], estimatedTokens: 4, bytes: 11,
  })
  expect(calls).toEqual([
    'pull:first', 'measure:first', 'pull:second', 'measure:second', 'pull:fraction', 'measure:fraction',
  ])
  expect(plans.next().value).toEqual({
    batchIndex: 1, items: [item(2, 'fraction'), item(3, 'last')], estimatedTokens: 3.5, bytes: 12,
  })
  expect(plans.next().done).toBe(true)
  expect(calls.slice(-2)).toEqual(['pull:last', 'measure:last'])
})
