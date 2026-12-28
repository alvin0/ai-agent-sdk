import type { Publication, RunEffects, SessionAbort, SessionResume, SessionReceipt,
  SessionRunPort } from "./run-commands.ts"
import type { Completion } from "./run-protocol.ts"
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
  return command instanceof Promise ? command.then(receipt => submit(session, receipt)) : submit(session, command)
}

function submit(session: SessionRunPort, receipt: SessionReceipt): Work<Publication> {
  return receipt.kind === "abort" ? session.abort(receipt.input) : session.resume(receipt.input)
}

// Only the discriminants cross back into Rust. Payloads, callbacks and
// potentially large model chunks remain in their original JS objects.
export function completeBatch(
  this: RunEffects, packet: Publication, replies: Completion[] | null | undefined,
): Work<SessionReceipt> {
  const effects = this
  const stamp = effects.stamp()
  if (!replies) {
    const pending = effects.interruptedModel(stamp)
    const abort = (metadata: Omit<SessionAbort, "stamp">): SessionReceipt => ({
      kind: "abort", input: {
        stamp, ...metadata, reaction: effects.reaction,
        providerSequence: effects.takeObservationReceipt(),
        ...(effects.markModelDispatchAbort(packet.step.effects) ? { beforeModelDispatch: true as const } : {}),
        ...(replies === null ? { performed: true as const } : {}),
        ...(effects.marks.threw ? { threw: true as const } : {}),
      },
    })
    return pending instanceof Promise ? pending.then(abort) : abort(pending)
  }
  let tags = ""
  for (const reply of replies) {
    tags += reply.kind
    if ("eof" in reply) tags += ":" + reply.eof
    tags += ","
  }
  const scope = effects.publicationScope(tags)
  const input: SessionResume = { replies, stamp, background: effects.takeBackground() }
  if (scope !== "retain") input.providerSequence = effects.takeObservationReceipt()
  if (scope === "model") {
    input.modelReport = effects.modelReport
    input.modelTiming = effects.modelTiming
    input.accountingStop = effects.accountingStop
  }
  return { kind: "resume", input }
}
