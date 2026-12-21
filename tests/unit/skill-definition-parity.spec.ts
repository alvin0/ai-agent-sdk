import { expect, it } from 'vitest'
import { defineSkill, defineSkillProvider, validateCandidate } from '../../packages/core/src/agent/skill/definition.ts'
import fixture from '../fixtures/parity/skill/definition.json'

it.each(fixture.rows.map((row, index) => ({ row, expected: fixture.outcomes[index]! })))(
  'replays definition admission from TypeScript',
  ({ row: [operation, input], expected }) => {
    const invoke = (): unknown => {
      if (operation === 'define') return defineSkill(input as Parameters<typeof defineSkill>[0])
      if (operation === 'candidate') {
        return validateCandidate(input as Parameters<typeof validateCandidate>[0], 'fixture') ?? null
      }
      return defineSkillProvider({
        ...(input as object), async list() { return [] },
      } as unknown as Parameters<typeof defineSkillProvider>[0])
    }
    if (expected.error) expect(invoke).toThrow(expect.objectContaining(expected.error))
    else expect(invoke()).toEqual(expected.value)
  },
)
