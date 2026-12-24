import { effectReceipt } from "./run-effect-binding.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import type { Publication, RunEffects, SessionReceipt } from "./run-commands.ts"
import { deliverObservation, deliverEstimate } from "./run-session-receipts.ts"
import { applyEffects } from "./run-effect-driver.ts"
import type { Completion, Effect } from "./run-protocol.ts"

type Batch = Publication & { dispatch?: "observe" | "estimate" | "resume" | "apply" | "capability" }

function bindPublication(publication: Batch, effects: RunEffects): void {
  if (publication.retireToolTimers !== undefined) effects.retireToolTimers(publication.retireToolTimers)
  if (publication.modelToolSlots !== undefined) effects.projectProgramTools(publication.modelToolSlots)
  if (publication.detachedAround !== undefined) effects.publishDetached(publication.detachedAround)
  if (publication.rootCorrelation !== undefined) effects.bindRunLogger(publication.rootCorrelation)
  if (publication.forgetSpans === undefined) return
  for (const handle of publication.forgetSpans) effects.observer?.forgetSpan(handle)
}

export function nextSessionCommand(publication: Batch, effects: RunEffects): SessionReceipt | Promise<SessionReceipt> {
  const action = publication.dispatch
  if (action === undefined) {
    // Admission failures and externally supplied control packets retain the
    // live, member-before-argument path and its original exception precedence.
    return effectReceipt("publication",
      { publication, effects, host: { LifecycleHookStop, deliverObservation, deliverEstimate } })
  }
  bindPublication(publication, effects)
  if (action === "observe") return deliverObservation(publication.observations!, effects)
  if (action === "estimate") return deliverEstimate(publication.estimateUsage!, effects)
  if (publication.providerScope !== undefined) effects.beginObservationScope(publication.providerScope)
  if (action === "resume") {
    return effects.resume<SessionReceipt>(publication.step.effects, replies => effects.complete(publication, replies),
      publication)
  }
  const perform = action === "capability" ? effects.issueCapability : effects.perform
  return applyEffects<Effect, Completion, SessionReceipt, Publication>(effects.signal, publication.step.effects,
    perform, effects, publication)
}
