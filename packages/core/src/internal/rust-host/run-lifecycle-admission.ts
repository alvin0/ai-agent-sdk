import { effectReceipt } from "./run-effect-binding.ts"
import { performWire } from "./host-executor.ts"
import { timedScope } from "./run-abort-scope.ts"
import type { HookMessageEvent } from "./agent-hook-registry.ts"
import type { Accepted, captureLifecycle } from "./run-lifecycle-wave.ts"
import { admissionPayload, type LifecycleAdmission } from "./run-admission-payload.ts"
export { admissionPayload, type LifecycleAdmission } from "./run-admission-payload.ts"

export type AdmissionCallbacks = ReturnType<typeof captureLifecycle>

export function performLifecycleAdmission(
  registration: AdmissionCallbacks,
  effect: { agentId?: string; agentType?: string; request: LifecycleAdmission; runId?: string; conversationId: string; turn?: number; step?: number },
  signal: AbortSignal,
  override?: { conversationId: string | undefined },
  awaitForegroundTeardown = false,
): Accepted | Promise<Accepted> {
  return effectReceipt("admitWave", registration, effect, signal, override, awaitForegroundTeardown,
    performWire, { timedScope, admissionPayload })
}

type EndPort = {
  endLifecycle?(input: string): string
  finishLifecycle?(receipt: string): string
}

export function endLifecycleEffect(
  engine: EndPort, registration: AdmissionCallbacks, reason: "close" | "reset" | "error",
  conversationId?: string, publish?: (event: HookMessageEvent) => void, runId?: string,
): Promise<void> | undefined {
  registration.close()
  if (registration.metadata.length === 0) return undefined
  const { endLifecycle, finishLifecycle } = engine
  if (endLifecycle === undefined || finishLifecycle === undefined) throw new Error("Missing lifecycle termination binding")
  const effect = JSON.parse(endLifecycle.call(engine, JSON.stringify({ reason, conversationId: conversationId ?? "" }))) as
    { id: number; request: LifecycleAdmission; conversationId: string } | null
  if (effect === null) return undefined
  const signal = new AbortController().signal
  const produced = performLifecycleAdmission(registration,
    runId === undefined ? effect : { ...effect, runId }, signal, runId === undefined ? { conversationId } : undefined)
  const complete = (reply: Accepted) => {
    const packet = finishLifecycle.call(engine, JSON.stringify({ id: effect.id, reply }))
    if (publish === undefined) return
    for (const message of JSON.parse(packet) as string[]) {
      publish({
        type: "hook-system-message", hookEventName: "SessionEnd", message,
        ...(conversationId === undefined ? {} : { conversationId }),
      })
    }
  }
  if (produced instanceof Promise) return produced.then(complete)
  complete(produced)
  return undefined
}
