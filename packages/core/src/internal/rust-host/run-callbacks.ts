import type { Accepted as LifecycleReceipt } from "./run-lifecycle-wave.ts"
import { performLifecycleAdmission } from "./run-lifecycle-admission.ts"
import type { TurnOutcome } from "../../agent/loop/event-types.ts"
import { invokeTimedHook, type HookTiming } from "./run-hook-timing.ts"
import type { Completion, Effect } from "./run-protocol.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { EffectLease } from "./run-leases.ts"
import type { HistorySnapshot } from "../../agent/history/history.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export interface HookContext {
  handoff?: number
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

interface SkillList { discover(): unknown; value?: unknown }

async function listSkills(list: SkillList, id: number, failed: Failed, resume: () => unknown) {
  try { list.value = await list.discover() }
  catch (error) { return { ...failed(id, error), skills: true } }
  return resume()
}

export function admitLifecycle(effect: Action<"lifecycleAdmission">, direct: Host, signal: AbortSignal,
  context: HookContext | undefined, failed: Failed, list?: SkillList,
): unknown {
  if (list) return listSkills(list, effect.id, failed, () => admitLifecycle(effect, direct, signal, context, failed))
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
