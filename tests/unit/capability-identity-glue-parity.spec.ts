import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { assertCapabilityIdentityNamespace, isCapabilityIdentityError } from '../../packages/core/src/errors/capability-identity.ts'

const { cases } = JSON.parse(readFileSync(new URL('../fixtures/parity/composition/identity-conflicts.json', import.meta.url), 'utf8')) as {
  cases: { words: number[][]; conflict: unknown }[]
}

it('replays conflict positions and error fields with exact UTF-16 identity', () => {
  for (const { words, conflict } of cases) {
    const names = words.map(units => String.fromCharCode(...units))
    let actual: unknown = null
    try {
      assertCapabilityIdentityNamespace('TOOL_NAME_CONFLICT', 'tool-name', names)
    } catch (error) {
      if (!isCapabilityIdentityError(error)) throw error
      expect(error.code).toBe('TOOL_NAME_CONFLICT')
      actual = error.conflict
    }
    expect(actual).toEqual(conflict)
  }
})
