import { expect, it } from 'vitest'
import {
  booleanQuestion, choiceQuestion, scoreQuestion, type BooleanQuestion, type DecisionDescription,
} from '@alvin0/ai-agent-sdk-decision-adapter'
import fixtures from '../fixtures/parity/decision/question-constructors.json'

it('replays question constructors without copying their inputs', () => {
  for (const fixture of fixtures) {
    const instructions = fixture.args[0] as DecisionDescription
    const detail: unknown = fixture.args[1]
    const result = fixture.kind === 'choice'
      ? choiceQuestion(instructions, detail as Readonly<Record<string, DecisionDescription | null>>)
      : fixture.kind === 'score'
        ? scoreQuestion(instructions, detail as readonly DecisionDescription[])
        : booleanQuestion(instructions, detail as BooleanQuestion['criteria'])
    expect(result).toEqual(fixture.value)
    expect(result.instructions).toBe(instructions)
    if (result.type === 'choice') expect(result.options).toBe(detail)
    if (result.type === 'score') expect(result.levels).toBe(detail)
    if (result.type === 'boolean') {
      expect(result.criteria).toBe(detail)
      expect(Object.hasOwn(result, 'criteria')).toBe(detail !== undefined)
    }
  }
})
