import { effectReceipt } from "./run-effect-binding.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import { AgentRunError } from "../../agent/accounting/error.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import type { Publication, RunEffects, SessionReceipt } from "./run-commands.ts"
import { completeBatch, deliverObservation, deliverEstimate } from "./run-session-receipts.ts"
import { applyEffects } from "./run-effect-driver.ts"
import type { Completion, Effect } from "./run-protocol.ts"

type Batch = Publication & { dispatch?: "observe" | "estimate" | "resume" | "apply" | "capability" }

/** Hand over what a packet leaves behind: its open callbacks, and the failed hooks for the log. */
export function leavePublication({ hookFailures }: Publication, effects: RunEffects): void {
  if (hookFailures !== undefined) effects.warnHooks(hookFailures)
}

function bindPublication(publication: Batch, effects: RunEffects): void {
  if (publication.retireToolTimers !== undefined) effects.retireToolTimers(publication.retireToolTimers)
  if (publication.modelToolSlots !== undefined) effects.projectProgramTools(publication.modelToolSlots)
  if (publication.rootCorrelation !== undefined) effects.bindRunLogger(publication.rootCorrelation)
  leavePublication(publication, effects)
  if (publication.forgetSpans === undefined) return
  for (const handle of publication.forgetSpans) effects.observer?.forgetSpan(handle)
}

function resumePublication(effects: RunEffects, packet: Publication, classify: RunEffects["publicationScope"]) {
  return effects.resume<SessionReceipt>(packet.step.effects,
    replies => completeBatch.call(effects, packet, replies, classify), packet)
}

export function nextSessionCommand(publication: Batch, effects: RunEffects): SessionReceipt | Promise<SessionReceipt> {
  const action = publication.dispatch
  if (action === undefined) {
    // Admission failures and externally supplied control packets retain the
    // live, member-before-argument path and its original exception precedence.
    return effectReceipt("publication",
      { publication, effects,
        host: { AgentRunError, LifecycleHookStop, deliverObservation, deliverEstimate, diagnosticErrorCode,
          resumePublication } })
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
    perform, effects, publication, effects.reactions)
}
