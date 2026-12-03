import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

export const ToolRoundPolicy = {
  None: 0,
  Concluded: 1,
  Aborted: 2,
  UsageRequired: 3,
  UsageUnavailable: 4,
} as const

export type ToolRoundPolicy = typeof ToolRoundPolicy[keyof typeof ToolRoundPolicy]
const policies = Object.values(ToolRoundPolicy)

export function toolRoundPolicy(
  concluded: boolean, aborted: boolean, usageRequired: boolean, usageUnavailable: boolean,
): ToolRoundPolicy {
  const runtime = getRustRuntime()
  if (runtime !== undefined) {
    const flags = Number(concluded) | Number(aborted) << 1 | Number(usageRequired) << 2 | Number(usageUnavailable) << 3
    const code = runtime.toolRoundStop(flags)
    const policy = policies[code]
    if (policy === undefined) throw new Error(`Unknown tool round policy: ${code}`)
    return policy
  }
  if (concluded) return ToolRoundPolicy.Concluded
  if (aborted) return ToolRoundPolicy.Aborted
  if (usageRequired) return ToolRoundPolicy.UsageRequired
  return usageUnavailable ? ToolRoundPolicy.UsageUnavailable : ToolRoundPolicy.None
}
