import { History } from "../../agent/history/history.ts"
import { imagePlaceholderHandle, resolveImageRetention } from "../../agent/history/image-retention.ts"
import { getRustRuntime } from "../rust-runtime/index.ts"
import { pullBatches, type EventHandoff } from "./host-executor.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { StreamAbortError } from "../../agent/loop/turn/cancellation.ts"
import { freezePacket } from "./freeze-packet.ts"
import { runSpanId, runTraceId, turnIdentity } from "./run-entropy.ts"
import { catalogPorts, turnCatalog } from "./run-turn-policy.ts"
import { turnRequest, toolSchema, turnTrace } from "./run-request.ts"
import { contextRegistrations } from "./run-context-section.ts"
import { turnHooks } from "./run-hook-facts.ts"
import { toolPolicyRegistrations, toolRegistrations } from "./run-registrations.ts"
import { hookTiming } from "./run-hook-timing.ts"
import { markValidatedControl } from "../../agent/tool/generated-control.ts"
import { captureLifecycle } from "./run-lifecycle-wave.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { spillReader } from "./run-spill-reader.ts"
import { workStamp } from "./run-work-clock.ts"
import type { AgentEvent } from "../../agent/loop/types.ts"
import type { RunTurnOptions } from "../../agent/loop/turn/types.ts"
import type { AgentRunEvent, RunAgentOptions } from "../../agent/mode/run-agent.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { snapshotHooks } from "./run-turn-snapshot.ts"
import { callerHistorySnapshot, sharedRunHistory } from "./run-history-handle.ts"
import { openTurnInput } from "./run-turn-input.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runEffects, runStamp } from "./run-engine-effects.ts"
import { driveWithLifecycle } from "./agent-hook-run.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import { turnAccounting } from "./run-turn-accounting.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { executeHost, advanceRunSession } from "./run-host-executor.ts"
import { captureTurn } from "./run-program-capabilities.ts"
import { programGenerations } from "./run-program-host.ts"

type Emit<T> = (batch: readonly T[], controller: AbortController, defer: EventHandoff,
  reason: string) => Promise<boolean>

async function refuse(options: RunAgentOptions, emit: Emit<AgentRunEvent>, reason: unknown,
  start: AgentRunEvent | null) {
  const controller = new AbortController()
  const scope = runAbortScope(controller, options.signal)
  async function send(event: AgentRunEvent) {
    await emit([Object.freeze(event)], controller, false, "error")
  }
  try {
    await driveWithLifecycle(options, scope.signal, send, async (_, __, publish) => {
      if (start) await publish(start)
      throw reason
    })
  } finally {
    scope.dispose()
  }
}

function turnPort<T>(input: RunTurnOptions | RunAgentOptions, purpose: "Turn" | "Agent") {
  const { wait, ...catalog } = turnCatalog()
  const start = effectReceipt<(emit: Emit<T>, sink?: boolean) => Promise<void>>("turnPort", input, purpose, {
    captureTurn, refuse, ...catalog, executeHost, advanceRunSession, endLifecycleEffect, runStamp, StreamAbortError,
    LifecycleHookStop, deepFreeze, freezePacket,
    getRustRuntime, History, sharedRunHistory, callerHistorySnapshot, snapshotHooks, captureLifecycle, spillReader,
    runAbortScope, toolSchema, selfCheckSchema, clarificationSchema, turnRequest, toolRegistrations,
    contextRegistrations, hookTiming, turnHooks, toolPolicyRegistrations, turnIdentity, runSpanId, runTraceId,
    workStamp, ...catalogPorts, turnTrace, turnAccounting, markValidatedControl, programGenerations, runEffects,
    constant: (logger: unknown) => () => logger,
    openTurnInput, decodeRunPublication, resolveImageRetention, imagePlaceholderHandle,
  })
  return (emit: Emit<T>, sink?: boolean) => start(
    (batch, ctrl, defer, reason) => emit(batch, ctrl, wait() ?? defer, reason), sink,
  )
}

export function runInlineAgentHost(options: RunAgentOptions): AsyncIterable<AgentRunEvent> {
  return pullBatches<AgentRunEvent>(emit => turnPort<AgentRunEvent>(options, "Agent")(emit))
}

export function runTurnHost(options: RunTurnOptions): AsyncIterable<AgentEvent> {
  return pullBatches<AgentEvent>(emit => turnPort<AgentEvent>(options, "Turn")(emit))
}

export async function deliverTurnHost(options: RunTurnOptions, receive: (event: AgentEvent) => Promise<void>) {
  return turnPort<AgentEvent>(options, "Turn")(async batch => {
    for (const event of batch) await receive(event)
    return true
  }, true)
}
