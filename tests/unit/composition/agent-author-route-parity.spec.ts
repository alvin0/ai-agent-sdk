import { describe, expect, it, vi } from 'vitest'
import { cloneAgent, defineAgent } from '../../../packages/core/src/composition/agent/author.ts'
import type { RuntimeAgentDefinitionInput } from '../../../packages/core/src/composition/agent/types.ts'
import recording from '../../fixtures/parity/composition/agent-author-route.json'

describe('recorded public agent authoring routes', () => {
  it.each(recording)('routes the $fact model field', row => {
    const getter = vi.fn(() => { throw new Error('getter invoked') })
    const input = {
      id: 'sample-agent',
      instructions: 'Fixture',
      ...(row.fact === 'string' ? { provider: 'sample' } : {}),
      ...('model' in row ? { model: row.model } : {}),
    }
    if (row.fact === 'accessor') Object.defineProperty(input, 'model', { get: getter })

    const define = () => defineAgent(input as unknown as RuntimeAgentDefinitionInput)
    if (row.outcome.name === undefined) {
      const definition = define()
      const cloned = cloneAgent(definition, { id: 'clone-agent' })
      expect({
        family: 'createSession' in definition ? 'advanced' : 'runtime',
        cloneFamily: 'createSession' in cloned ? 'advanced' : 'runtime',
        cloneId: cloned.id,
      }).toEqual(row.outcome)
    } else {
      expect(define).toThrow(expect.objectContaining(row.outcome))
    }
    expect(getter).not.toHaveBeenCalled()
  })
})
