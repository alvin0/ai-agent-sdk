import { describe, expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'

describe('agent definition policy', () => {
  it('stops at the first invalid bound and retains repeated getter reads', () => {
    const reads: string[] = []
    const input = {
      id: 'Agent_1',
      instructions: '\ufeff\u00a0Respond.',
      get maxTurns() {
        reads.push('maxTurns')
        return reads.length === 4 ? 0 : 1
      },
      get maxTokens(): number {
        throw new Error('later bound must stay unread')
      },
    }
    expect(() => defineAgent(input)).toThrow(new RangeError("agent maxTurns must be a positive safe integer or 'auto'"))
    expect(reads).toEqual(['maxTurns', 'maxTurns', 'maxTurns', 'maxTurns'])
  })

  it('preserves coercion on the final read and propagates its error by identity', () => {
    const failure = new Error('final operand')
    let calls = 0
    const input = {
      id: 'definition', instructions: 'Respond.',
      get maxTokens(): number {
        if (++calls < 3) return 1
        return { valueOf() { throw failure } } as unknown as number
      },
    }
    let thrown: unknown
    try { defineAgent(input) } catch (error) { thrown = error }
    expect(thrown).toBe(failure)
    expect(calls).toBe(3)
  })
})
