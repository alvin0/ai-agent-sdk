import { describe, expect, it } from 'vitest'
import { resolveBounds } from '../../packages/core/src/agent/loop/turn/config.ts'
import {
  type AgentCompactionOptions, isCapturedCompactionConfig, resolveCompactionConfig,
} from '../../packages/core/src/agent/memory/compaction-config.ts'

describe('Core agent option policy', () => {
  it('keeps scalar bounds ahead of reminder-array effects', () => {
    const reads: string[] = []
    const failure = new Error('reminder inspection')
    const reminders = [2, 1]
    Object.defineProperty(reminders, 'some', {
      get() { reads.push('some'); throw failure },
    })
    expect(() => resolveBounds({ maxTotalTokens: 0, toolBudgetRemindAt: reminders })).toThrow(
      "maxTotalTokens must be a positive safe integer or 'auto'",
    )
    expect(reads).toEqual([])
    expect(() => resolveBounds({ maxTotalTokens: 8, toolBudgetRemindAt: reminders })).toThrow(failure)
    expect(reads).toEqual(['some'])
    const successfulReminders = [3, 1]
    const resolved = resolveBounds({ toolBudgetRemindAt: successfulReminders, maxToolCalls: 'auto' })
    expect(resolved.toolBudgetRemindAt).toBe(successfulReminders)
    expect(resolved.maxToolCalls).toBe(Infinity)
  })

  it('keeps repeated compaction reads in order across a reentrant getter', () => {
    const reads: string[] = []
    let timeoutReads = 0
    const options = {
      get retainTokens() { reads.push('tokens'); return undefined as never },
      get thresholdRatio() { reads.push('threshold'); return 0.7 },
      get auto() {
        reads.push('auto')
        expect(resolveCompactionConfig({ retainTokens: 3 }).retainTokens).toBe(3)
        return false
      },
      get summaryTimeoutMs() { reads.push('timeout'); return ++timeoutReads },
    }
    const result = resolveCompactionConfig(options)
    expect(reads).toEqual(['threshold', 'tokens', 'auto', 'tokens', 'timeout', 'timeout'])
    expect(result.summaryTimeoutMs).toBe(2)
    expect(result.retainRatio).toBe(0.2)
    expect(Object.isFrozen(result)).toBe(true)
    expect(isCapturedCompactionConfig(result)).toBe(true)
  })

  it('preserves compaction trim and getter exceptions from the original host objects', () => {
    const reads: string[] = []
    const failure = new Error('trim')
    const provider = { trim() { reads.push('trim'); throw failure } }
    const options = {
      get summarizationProvider() { reads.push('provider'); return provider as unknown as string },
      get summarizationModel() { reads.push('model'); return 'model' },
    } satisfies AgentCompactionOptions
    expect(() => resolveCompactionConfig(options)).toThrow(failure)
    expect(reads).toEqual(['provider', 'model', 'provider', 'trim'])
  })

  it('observes a numeric predicate replaced by a getter at the original validation point', () => {
    const original = Number.isFinite
    const reads: string[] = []
    const options = {
      get thresholdRatio() {
        reads.push('threshold')
        Number.isFinite = () => { reads.push('finite'); return false }
        return 0.8
      },
      get retainTokens() { reads.push('tokens'); return 40 },
    }
    try {
      expect(() => resolveCompactionConfig(options)).toThrow('agent compaction thresholdRatio must be > 0 and < 1')
      expect(reads).toEqual(['threshold', 'finite'])
    } finally { Number.isFinite = original }
  })

  it('keeps timeout property presence when a host predicate accepts the second getter value', () => {
    const original = Number.isSafeInteger
    let reads = 0
    const options = {
      get summaryTimeoutMs() {
        if (++reads === 1) return 20
        Number.isSafeInteger = () => true
        return undefined as never
      },
    }
    try {
      const result = resolveCompactionConfig(options)
      expect(Object.hasOwn(result, 'summaryTimeoutMs')).toBe(true)
      expect(result.summaryTimeoutMs).toBeUndefined()
      expect(reads).toBe(2)
    } finally { Number.isSafeInteger = original }
  })

})
