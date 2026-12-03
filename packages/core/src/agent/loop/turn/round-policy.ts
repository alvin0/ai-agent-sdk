import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'
import type { modelRound } from './model-round.ts'

export const RoundPolicy = {
  Aborted: 0,
  Error: 1,
  UsageRequired: 2,
  Retry: 3,
  MaxTokens: 4,
  UsageUnavailable: 5,
  Finalize: 6,
  Completed: 7,
  Dispatch: 8,
} as const

export type RoundPolicy = typeof RoundPolicy[keyof typeof RoundPolicy]
const policies = Object.values(RoundPolicy)

type Facts = {
  finish: Awaited<ReturnType<typeof modelRound>>['finish']['kind']
  aborted: boolean
  usageRequired: boolean
  hasUsageStop: boolean
  hasCalls: boolean
  hasTools: boolean
  usageUnavailable: boolean
  dedicatedFinal: boolean
}

function finishFlag(finish: Facts['finish']): number {
  if (finish === 'aborted') return 1
  if (finish === 'error') return 2
  return finish === 'max-tokens' ? 3 : 0
}

function encodeFacts(facts: Facts): number {
  return finishFlag(facts.finish) | Number(facts.aborted) << 2
    | Number(facts.usageRequired) << 3 | Number(facts.hasUsageStop) << 4
    | Number(facts.hasCalls) << 5 | Number(facts.hasTools) << 6
    | Number(facts.usageUnavailable) << 7 | Number(facts.dedicatedFinal) << 8
}

function earlyPolicy(facts: Facts): RoundPolicy | undefined {
  if (facts.aborted || facts.finish === 'aborted') return RoundPolicy.Aborted
  if (facts.finish === 'error' && facts.hasUsageStop) return RoundPolicy.Error
  if (facts.usageRequired && (!facts.hasCalls || !facts.hasTools)) return RoundPolicy.UsageRequired
  return undefined
}

function finalPolicy(facts: Facts): RoundPolicy {
  if (facts.finish === 'max-tokens' && !facts.usageRequired) return RoundPolicy.MaxTokens
  if (!facts.hasCalls && facts.usageUnavailable) return RoundPolicy.UsageUnavailable
  if (!facts.hasCalls && facts.dedicatedFinal) return RoundPolicy.Finalize
  return facts.hasCalls && facts.hasTools ? RoundPolicy.Dispatch : RoundPolicy.Completed
}

function compatibilityPolicy(facts: Facts): RoundPolicy {
  const early = earlyPolicy(facts)
  if (early !== undefined) return early
  if (facts.finish === 'error' && !facts.usageRequired) return RoundPolicy.Retry
  return finalPolicy(facts)
}

export function decideRound(facts: Facts): RoundPolicy {
  const runtime = getRustRuntime()
  if (runtime === undefined) return compatibilityPolicy(facts)
  const code = runtime.roundDecision(encodeFacts(facts))
  const policy = policies[code]
  if (policy === undefined) throw new Error(`Unknown model round policy: ${code}`)
  return policy
}
