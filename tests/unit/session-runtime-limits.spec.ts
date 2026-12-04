import { describe, expect, it } from 'vitest'
import { resolveRuntimeLimits } from '../../packages/core/src/agent/define/session/config.ts'

describe('captured session runtime limits', () => {
  it('spreads accessors in enumeration order before choosing the first invalid limit', () => {
    const reads: string[] = []
    const input = {
      get toolResultOverflow() { reads.push('overflow'); return 'invalid' as never },
      get teardownTimeoutMs() { reads.push('timeout'); return 2 ** 31 },
      get maxTotalTokens() { reads.push('tokens'); return 1.5 },
    }
    expect(() => resolveRuntimeLimits(input)).toThrow(
      "agent runtimeLimits.maxTotalTokens must be a positive safe integer or 'auto'",
    )
    expect(reads).toEqual(['overflow', 'timeout', 'tokens'])
  })

  it('preserves original snapshot keys, enumerability, and value identity', () => {
    const symbol = Symbol('diagnostic')
    const metadata = { marker: 1 }
    const input = Object.create({ maxTotalTokens: 0 }) as { observerTimeoutMs: number }
    Object.defineProperties(input, {
      observerTimeoutMs: { value: 15, enumerable: true },
      hidden: { value: true, enumerable: false },
      [symbol]: { value: metadata, enumerable: true },
    })
    const values = resolveRuntimeLimits(input)
    expect(Reflect.ownKeys(values)).toEqual(['observerTimeoutMs', symbol])
    expect(Object.getOwnPropertyDescriptor(values, symbol)?.value).toBe(metadata)
    expect(Object.getOwnPropertyDescriptor(values, 'observerTimeoutMs')).toEqual({
      value: 15, enumerable: true, writable: false, configurable: false,
    })
  })

  it('preserves repeated reads of a property inherited by the spread snapshot', () => {
    let reads = 0
    let error: unknown
    Object.defineProperty(Object.prototype, 'maxTotalTokens', {
      configurable: true,
      get() { return ++reads < 3 ? 1 : 0 },
    })
    try {
      resolveRuntimeLimits({})
    } catch (caught) {
      error = caught
    } finally {
      Reflect.deleteProperty(Object.prototype, 'maxTotalTokens')
    }
    expect(reads).toBe(4)
    expect(error).toBeInstanceOf(RangeError)
    expect(error).toMatchObject({
      message: "agent runtimeLimits.maxTotalTokens must be a positive safe integer or 'auto'",
    })
  })

  it.each([
    [{ maxTotalTokens: 10, finalReportReserveTokens: 10, finalizeSteps: 9 },
      'agent runtimeLimits.finalReportReserveTokens must be a non-negative safe integer below maxTotalTokens'],
    [{ teardownTimeoutMs: 'auto' as never, onExhausted: 'invalid' as never },
      'agent runtimeLimits.teardownTimeoutMs must be a positive safe integer'],
    [{ teardownTimeoutMs: Infinity, onExhausted: 'invalid' as never },
      'Timeout must be a bounded integer number of milliseconds'],
    [{ repeatToolLimit: 2, toolCycleLimit: 1 },
      'agent runtimeLimits.repeatToolLimit must be >= repeatToolWarningAt'],
    [{ repeatToolLimit: 3, toolCycleLimit: 1 },
      'agent runtimeLimits.toolCycleLimit must be >= toolCycleWarningAt'],
  ] as const)('reports the original error for %j', (input, message) => {
    expect(() => resolveRuntimeLimits(input)).toThrow(message)
  })
})
