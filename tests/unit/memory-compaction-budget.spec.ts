import { expect, it } from 'vitest'
import { resolveCompactionBudget } from '../../packages/core/src/agent/memory/compaction-budget.ts'
import { resolveCompactionConfig } from '../../packages/core/src/agent/memory/compaction-config.ts'

it('resolves pressure and retention with output headroom and inferred windows', () => {
  const ratios = resolveCompactionConfig({ thresholdRatio: 0.8, retainRatio: 0.2 })
  const metadata = { contextWindow: 1000, outputReserve: 300 }
  expect(resolveCompactionBudget(ratios, undefined, 1400)).toBeNull()
  expect(resolveCompactionBudget(ratios, metadata, 1400)).toEqual({ thresholdTokens: 700, retainTokens: 140 })
  const absolute = resolveCompactionConfig({ maxInputTokens: 800, thresholdRatio: 0.8, retainRatio: 0.2 })
  expect(resolveCompactionBudget(absolute, null, 1400)).toEqual({ thresholdTokens: 800, retainTokens: 280 })
  const fixed = resolveCompactionConfig({ maxInputTokens: 800, retainTokens: 1 })
  expect(resolveCompactionBudget(fixed, metadata, 1400)).toEqual({ thresholdTokens: 700, retainTokens: 1 })
})

it('does not read unused values from application-owned lazy policies', () => {
  const policy = Object.freeze({
    ...resolveCompactionConfig(undefined),
    get thresholdRatio(): number { throw new Error('unneeded threshold ratio') },
    get retainTokens(): number { throw new Error('unneeded retention budget') },
  })
  expect(resolveCompactionBudget(policy, null, 100)).toBeNull()
})
