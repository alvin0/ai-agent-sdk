import { receiptScope } from "./run-entry.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import type { Publication, RunEffects, SessionAbort, SessionReceipt } from "./run-commands.ts"
import { deliverObservation, deliverEstimate } from "./run-session-receipts.ts"

export function nextSessionCommand(publication: Publication, effects: RunEffects): SessionReceipt | Promise<SessionReceipt> {
  effects.retireToolTimers(publication.retireToolTimers)
  if (publication.modelToolSlots !== undefined) effects.projectProgramTools(publication.modelToolSlots)
  effects.publishDetached(publication.detachedAround)
  if (publication.admissionFailure !== undefined) {
    const { message, code, report } = publication.admissionFailure
    if (code === "LIFECYCLE_HOOK_STOP") throw Object.assign(new LifecycleHookStop(message), { report })
    throw Object.assign(new Error(message), { code, report })
  }
  if (publication.rootCorrelation !== undefined) effects.bindRunLogger(publication.rootCorrelation)
  if (publication.forgetSpans !== undefined) {
    for (const handle of publication.forgetSpans) effects.observer?.forgetSpan(handle)
  }
  if (publication.observations !== undefined) {
    return deliverObservation(publication.observations, effects)
  }
  if (publication.estimateUsage !== undefined) {
    return deliverEstimate(publication.estimateUsage, effects)
  }
  if (publication.providerScope !== undefined) effects.beginObservationScope(publication.providerScope)
  return effects.resume<SessionReceipt>(publication.step.effects, replies => {
    const stamp = effects.stamp()
    if (replies === undefined) {
      const metadata = effects.interruptedModel(stamp)
      const abort = (input: Omit<SessionAbort, "stamp">): SessionReceipt => ({
        kind: "abort", input: {
          stamp, ...input, providerSequence: effects.takeObservationReceipt(),
          ...(effects.markModelDispatchAbort(publication.step.effects) ? { beforeModelDispatch: true as const } : {}),
        },
      })
      return metadata instanceof Promise ? metadata.then(abort) : abort(metadata)
    }
    let scope: ReturnType<typeof receiptScope> = "retain"
    for (const reply of replies) scope = receiptScope(scope, reply)
    return {
      kind: "resume",
      input: {
        replies, stamp, background: effects.takeBackground(),
        ...(scope !== "retain" ? { providerSequence: effects.takeObservationReceipt() } : {}),
        ...(scope === "model" ? {
          modelReport: effects.modelReport, modelTiming: effects.modelTiming, accountingStop: effects.accountingStop,
        } : {}),
      },
    }
  }, publication)
}
