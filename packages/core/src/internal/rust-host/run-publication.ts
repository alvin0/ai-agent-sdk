import { effectReceipt } from "./run-effect-binding.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import type { Publication, RunEffects, SessionReceipt } from "./run-commands.ts"
import { deliverObservation, deliverEstimate } from "./run-session-receipts.ts"

export function nextSessionCommand(publication: Publication, effects: RunEffects): SessionReceipt | Promise<SessionReceipt> {
  return effectReceipt("publication", { publication, effects, host: { LifecycleHookStop, deliverObservation, deliverEstimate } })
}
