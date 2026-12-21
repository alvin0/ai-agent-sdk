import { expect, it } from 'vitest'
import { estimateContextTokens, measureContextWithEstimates } from '../../packages/core/src/agent/memory/token-estimator.ts'
import { defineSkill, skillSummary, validateSkillSource } from '../../packages/core/src/agent/skill/definition.ts'
import tokens from '../fixtures/parity/memory/token-estimator.json'
import skills from '../fixtures/parity/skill/definition-glue.json'

it.each(tokens)('replays the TypeScript context estimates', ({ input, total, estimates }) => {
  const options = input as unknown as Parameters<typeof estimateContextTokens>[0]
  expect(estimateContextTokens(options)).toBe(total)
  expect(measureContextWithEstimates(options)).toEqual({ total, estimates: Float64Array.from(estimates) })
})

it.each(skills)('replays the TypeScript skill definition $input.id', ({ input, definition, summary }) => {
  const skill = defineSkill(input as Parameters<typeof defineSkill>[0])
  expect(skill).toEqual(definition)
  expect(skillSummary(skill)).toEqual(summary)
  expect(() => validateSkillSource(skill)).not.toThrow()
})

it('keeps a manifest validation exception when iterator cleanup also throws', () => {
  const failure = { kind: 'original failure' }
  let closes = 0
  function* resources() {
    try {
      yield { get path(): string { throw failure } }
    } finally {
      closes++
      throw new Error('cleanup failure')
    }
  }
  let thrown: unknown
  try {
    defineSkill({
      id: 'example', description: 'Description', instructions: 'Instructions',
      resourceManifest: resources() as unknown as NonNullable<Parameters<typeof defineSkill>[0]['resourceManifest']>,
    })
  } catch (error) {
    thrown = error
  }
  expect(thrown).toBe(failure)
  expect(closes).toBe(1)
})
