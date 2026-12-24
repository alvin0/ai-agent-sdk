import type { Accepted as LifecycleReceipt } from "./run-lifecycle-wave.ts"
import { performLifecycleAdmission } from "./run-lifecycle-admission.ts"
import type { TurnOutcome } from "../../agent/loop/event-types.ts"
import { invokeTimedHook, type HookTiming } from "./run-hook-timing.ts"
import type { Completion, Effect } from "./run-protocol.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { SkillDiscovery } from "./run-capabilities.ts"
import { toolRegistrations } from "./run-registrations.ts"
import type { EffectLease } from "./run-leases.ts"
import type { HistorySnapshot } from "../../agent/history/history.ts"
import type { SdkLogger } from "../../logging/types.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export interface HookContext {
  step?: { plan?: import("./run-commands.ts").Publication["step"]["plan"] }
  hookTiming?: HookTiming
  finalizing?: true
  modelWaitMs?: number | undefined
  modelTools?: GenerateOptions["tools"]
  snapshot?: HistorySnapshot | undefined
  turnOutcome?: TurnOutcome | undefined
}


type Host = EffectLease["direct"]
type Action<K> = Extract<Effect, { kind: K }>
type Failed = (id: number, error: unknown) => Completion

export function admitLifecycle(effect: Action<"lifecycleAdmission">, direct: Host, signal: AbortSignal,
  context: HookContext | undefined, failed: Failed,
) {
  const settle = (reply: LifecycleReceipt): Completion => ({ kind: "lifecycleAdmission", id: effect.id, reply })
  try {
    const receipt = effectReceipt<ReturnType<typeof performLifecycleAdmission>>(
      "lifecycleAdmission", direct, effect, signal, context, performLifecycleAdmission, invokeTimedHook,
    )
    if (receipt instanceof Promise) return receipt.then(settle, error => failed(effect.id, error))
    const then = (receipt as unknown as PromiseLike<LifecycleReceipt>).then
    if (typeof then !== "function") return settle(receipt)
    return Promise.resolve<LifecycleReceipt>({ then: then.bind(receipt) }).then(
      settle, error => failed(effect.id, error))
  } catch (error) {
    return failed(effect.id, error)
  }
}

export function prepareSources(effect: Action<"prepareToolSources">, direct: Host,
  initial: readonly ToolDefinition[], bind: (tools: ToolDefinition[]) => void, logger: () => SdkLogger | undefined,
  failed: Failed,
) {
  const accept = (skills?: SkillDiscovery) => effectReceipt<Completion>(
    "prepareToolSources", direct, skills, logger(), initial, bind, toolRegistrations, effect.id,
  )
  let discovery: Promise<SkillDiscovery> | undefined
  try { discovery = direct?.discoverSkills?.() } catch (error) { return failed(effect.id, error) }
  return discovery === undefined ? accept() : Promise.resolve(discovery).then(accept, error => failed(effect.id, error))
}
