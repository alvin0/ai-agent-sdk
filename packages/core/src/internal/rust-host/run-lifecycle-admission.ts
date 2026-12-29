import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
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
  const { wave, payload } = effect.request
  const identity: Record<string, unknown> = {}
  if (override === undefined) identity.conversationId = effect.conversationId
  else if (override.conversationId !== undefined) identity.conversationId = override.conversationId
  if (override === undefined && effect.runId !== undefined) identity.runId = effect.runId
  for (const key of ["agentId", "agentType", "turn", "step"] as const) {
    const value = effect[key]
    if (value !== undefined) identity[key] = value
  }
  let handle = 0
  const reply = performLifecycleWave(registration.callbacks, {
    wave, payload: Object.assign(identity, fields(payload)), foreground: signal,
    retain: () => handle++, awaitForegroundTeardown,
    background: registration.signal, completeBackground: registration.completeBackground,
  })
  if (payload.kind !== "notification") return reply
  const defer = toolPolicy<boolean>("broker", { op: "notice", notice: payload.notificationType })
  return defer ? Promise.resolve(reply) : reply
}

type Admission = LifecycleAdmission["payload"]
type Intent = Extract<Admission, { kind: "lifecycle" }>["intent"]

function fields(payload: Admission) {
  switch (payload.kind) {
    case "notification": return { notificationType: payload.notificationType, message: payload.message }
    case "stopFailure": {
      const { failure } = payload.reason
      const error = payload.uncoded ? { message: (failure as { message: string }).message } : failure
      return { reason: payload.reason, error }
    }
    case "stop": return { reason: payload.reason, lastAssistantMessage: payload.lastAssistantMessage,
      stopHookActive: payload.stopHookActive }
    case "userPromptSubmit": return { prompt: payload.prompt, message: payload.message }
    case "lifecycle": return intentFields(payload.intent)
  }
}

function intentFields(intent: Intent) {
  switch (intent.kind) {
    case "subagentStart": return intent.worker
    case "subagentStop": return { agentId: intent.worker.agentId, agentType: intent.worker.agentType,
      lastAssistantMessage: intent.lastAssistantMessage, stopHookActive: intent.stopHookActive }
    case "start": return { source: intent.source }
    case "end": return { reason: intent.reason }
    case "instructionsLoaded": return { source: intent.id, loadReason: intent.loadReason }
    default: return { fromProvider: intent.from.provider, fromModel: intent.from.model, toProvider: intent.to.provider,
      toModel: intent.to.model }
  }
}

type EndPort = {
  endLifecycle?(input: string): string
  finishLifecycle?(receipt: string): string
}

type Ending = Parameters<typeof performLifecycleAdmission>[1] & { id: number }

export function endLifecycleEffect(
  engine: EndPort, registration: AdmissionCallbacks, reason: "close" | "reset" | "error",
  conversationId?: string, publish?: (event: HookMessageEvent) => void, runId?: string,
): Promise<void> | undefined {
  registration.close()
  if (registration.metadata.length === 0) return
  const { endLifecycle, finishLifecycle } = engine
  if (endLifecycle === undefined || finishLifecycle === undefined) {
    throw new Error("Missing lifecycle termination binding")
  }
  const effect = JSON.parse(endLifecycle.call(engine,
    JSON.stringify({ reason, conversationId: conversationId ?? "" }))) as Ending | null
  if (effect === null) return
  const signal = new AbortController().signal
  const task = runId === undefined ? effect : { ...effect, runId }
  const identity = runId === undefined ? { conversationId } : undefined
  const receipt = performLifecycleAdmission(registration, task, signal, identity)
  const complete = (reply: Accepted) => {
    const packet = finishLifecycle.call(engine, JSON.stringify({ id: effect.id, reply }))
    if (publish !== undefined) publishEnd(JSON.parse(packet) as string[], publish, effect, { conversationId, runId })
  }
  if (receipt instanceof Promise) return receipt.then(complete)
  complete(receipt)
  return undefined
}

function publishEnd(messages: string[], publish: (event: HookMessageEvent) => void, effect: Ending,
  { conversationId, runId }: { conversationId: string | undefined; runId: string | undefined }) {
  for (const message of messages) {
    publish({ type: "hook-system-message", hookEventName: "SessionEnd", message,
      ...(conversationId !== undefined && { conversationId }),
      ...(runId !== undefined && { runId }),
      ...(effect.turn !== undefined && { turn: effect.turn }),
      ...(effect.step !== undefined && { step: effect.step }),
    })
  }
}
