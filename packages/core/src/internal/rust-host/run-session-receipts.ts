import type { Publication, RunEffects, SessionReceipt, SessionRunPort } from "./run-commands.ts"
import { observationReceipts, type ObservationReply } from "./run-observation-effects.ts"
import type { UsageReceipt } from "./run-usage-estimator.ts"

type Work<T> = T | Promise<T>

export function deliverObservation(
  actions: NonNullable<Publication["observations"]>, effects: RunEffects,
): Work<SessionReceipt> {
  if (effects.observer === undefined) throw new Error("Missing observation capability")
  const pending = effects.observer.dispatch(actions)
  const receipt = (replies: ObservationReply[]): SessionReceipt => ({
    kind: "resume",
    input: {
      replies: [], stamp: effects.stamp(),
      observation: observationReceipts(replies),
    },
  })
  return pending instanceof Promise ? pending.then(receipt) : receipt(pending)
}

export function deliverEstimate(
  estimate: NonNullable<Publication["estimateUsage"]>, effects: RunEffects,
): Work<SessionReceipt> {
  const pending = effects.estimateUsage(estimate)
  const receipt = (estimatedUsage: UsageReceipt): SessionReceipt => ({
    kind: "resume", input: { replies: [], stamp: effects.stamp(), estimatedUsage },
  })
  return pending instanceof Promise ? pending.then(receipt) : receipt(pending)
}

export function submitSession(session: SessionRunPort, command: Work<SessionReceipt>): Work<Publication> {
  const apply = (receipt: SessionReceipt) => receipt.kind === "abort"
    ? session.abort(receipt.input)
    : session.resume(receipt.input)
  return command instanceof Promise ? command.then(apply) : apply(command)
}
