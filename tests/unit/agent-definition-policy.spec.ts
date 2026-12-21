import { describe, expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'

describe('agent definition policy', () => {
  it('validates the first invalid bound from a single snapshot', () => {
    let turns = 0
    let tokens = 0
    const input = {
      id: 'Agent_1',
      instructions: '\ufeff\u00a0Respond.',
      get maxTurns() { return ++turns === 1 ? 0 : 1 },
      get maxTokens() { tokens++; return 0 },
    }
    expect(() => defineAgent(input)).toThrow(new RangeError("agent maxTurns must be a positive safe integer or 'auto'"))
    expect([turns, tokens]).toEqual([1, 1])
  })

  it('propagates capture errors by identity and never re-reads the captured limit', () => {
    const failure = new Error('capture')
    let calls = 0
    const input = {
      id: 'definition', instructions: 'Respond.',
      get maxTokens(): number {
        if (++calls === 1) return 1
        throw failure
      },
    }
    const agent = defineAgent(input)
    expect(agent.maxTokens).toBe(1)
    expect(calls).toBe(1)
    let thrown: unknown
    try { defineAgent(input) } catch (error) { thrown = error }
    expect(thrown).toBe(failure)
    expect(calls).toBe(2)
  })

  it.each([false, undefined] as const)('matches rich capture with compaction %s', compaction => {
    const input = {
      id: 'author', instructions: 'Read "\\n" \ud800.', ...(compaction === false ? { compaction } : {}),
    }
    const agent = defineAgent(input)
    const rich = defineAgent({ ...input, tools: [] })
    expect(Object.keys(agent)).toEqual(Object.keys(rich))
    expect(agent).toStrictEqual(rich)
    expect(agent.instructions).toBe(input.instructions)
    for (const value of [agent, agent.memory, agent.memory.seed, agent.skills, agent.tools, agent.skillOptions]) {
      expect(Object.isFrozen(value)).toBe(true)
    }
    expect(agent.tools).not.toBe(rich.tools)
  })

  it('preserves embedded NULs, nested construction and detached option values', () => {
    let reads = 0
    const agent = defineAgent({
      id: 'outer', instructions: 'first\0second',
      get provider() {
        reads++
        return defineAgent({ id: 'inner', provider: 'other', instructions: 'Read.' }).provider
      },
    })
    expect(agent.provider).toBe('other')
    expect(agent.instructions).toBe('first\0second')
    expect(reads).toBe(1)
  })

  it('captures each bound once then validates in policy order', () => {
    const reads: string[] = []
    const input = {
      id: 'Agent_1',
      instructions: '\ufeff\u00a0Respond.',
      get maxTurns() {
        reads.push('maxTurns')
        return reads.length === 1 ? 0 : 1
      },
      get maxTokens(): number {
        reads.push('maxTokens'); return 0
      },
    }
    expect(() => defineAgent(input)).toThrow(new RangeError("agent maxTurns must be a positive safe integer or 'auto'"))
    expect(reads).toEqual(['maxTurns', 'maxTokens'])
  })

  it('propagates an entry capture error by identity', () => {
    const failure = new Error('final operand')
    let calls = 0
    const input = {
      id: 'definition', instructions: 'Respond.',
      get maxTokens(): number {
        calls++
        throw failure
      },
    }
    let thrown: unknown
    try { defineAgent(input) } catch (error) { thrown = error }
    expect(thrown).toBe(failure)
    expect(calls).toBe(1)
  })
})
