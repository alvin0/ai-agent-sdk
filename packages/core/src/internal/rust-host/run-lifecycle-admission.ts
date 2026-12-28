import { effectReceipt } from "./run-effect-binding.ts"
import { performWire } from "./host-executor.ts"
import { timedScope } from "./run-abort-scope.ts"
import { runStamp } from "./run-model-io.ts"
import type { HookMessageEvent } from "./agent-hook-registry.ts"
import type { Accepted, captureLifecycle } from "./run-lifecycle-wave.ts"
import type { LifecycleAdmission } from "./run-admission-payload.ts"
export type { LifecycleAdmission } from "./run-admission-payload.ts"

export type AdmissionCallbacks = ReturnType<typeof captureLifecycle>

export function performLifecycleAdmission(
  registration: AdmissionCallbacks,
  effect: { agentId?: string; agentType?: string; request: LifecycleAdmission; runId?: string; conversationId: string;
    turn?: number; step?: number },
  signal: AbortSignal,
  override?: { conversationId: string | undefined },
  awaitForegroundTeardown?: boolean,
): Accepted | Promise<Accepted> {
  return effectReceipt("admitWave", registration, effect, signal, override, awaitForegroundTeardown,
    performWire, { timedScope, runStamp })
}

type EndPort = {
  endLifecycle?(input: string): string
  finishLifecycle?(receipt: string): string
}

export function endLifecycleEffect(
  engine: EndPort, registration: AdmissionCallbacks, reason: "close" | "reset" | "error",
  conversationId?: string, publish?: (event: HookMessageEvent) => void, runId?: string,
): Promise<void> | undefined {
  return effectReceipt("endLifecycle", { engine, registration, reason, conversationId, publish, runId,
    host: { performLifecycleAdmission } })
}
