import { History } from "../../agent/history/history.ts"
import { retainedHistoryLimits } from "./history-host.ts"
import { getRustRuntime } from "../rust-runtime/index.ts"
import { performWire, pullBatches } from "./host-executor.ts"
import { defaultTeardownMs } from "./run-settlement.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { StreamAbortError } from "../../agent/loop/turn/cancellation.ts"
import { freezePacket } from "./freeze-packet.ts"
import { turnChannel } from "./run-channels.ts"
import { runSpanId, runTraceId, turnIdentity } from "./run-entropy.ts"
import { catalogPorts, pinTurnCatalog } from "./run-turn-policy.ts"
import { turnRequest, toolSchema, turnTrace, turnFlags } from "./run-request.ts"
import { contextRegistrations } from "./run-context-section.ts"
import { turnHooks } from "./run-hook-facts.ts"
import { toolPolicyRegistrations, toolRegistrations } from "./run-registrations.ts"
import { hookTiming } from "./run-hook-timing.ts"
import { programQuestion } from "./run-program-question.ts"
import { captureLifecycle } from "./run-lifecycle-wave.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { runSpillReader } from "./run-spill-reader.ts"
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
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import { turnAccounting } from "./run-turn-accounting.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { executeHost, advanceRunSession } from "./run-host-executor.ts"
import { captureTurn } from "./run-program-capabilities.ts"
import { programGenerations } from "./run-program-host.ts"

type Emit<T> = (batch: readonly T[]) => Promise<boolean>

function directPort<T>(input: RunTurnOptions | RunAgentOptions, purpose: "Turn" | "Agent") {
  try {
    const { value, packet } = captureTurn(input, purpose)
    const pinned = pinTurnCatalog(value.tools)
    return (emit: Emit<T>, sink?: boolean) => effectReceipt<Promise<void>>("openTurn", packet, value, pinned, {
      emit, sink, executeHost, advanceRunSession, endLifecycleEffect, runStamp, defaultTeardownMs, StreamAbortError, deepFreeze, freezePacket,
      getRustRuntime, History, retainedHistoryLimits, sharedRunHistory, callerHistorySnapshot, snapshotHooks, captureLifecycle, runSpillReader,
      runAbortScope, toolSchema, selfCheckSchema, clarificationSchema, turnRequest, toolRegistrations,
      contextRegistrations, hookTiming, turnHooks, toolPolicyRegistrations, turnIdentity, runSpanId, runTraceId,
      workStamp, ...catalogPorts, turnFlags, turnTrace, turnAccounting, programQuestion, programGenerations, runEffects,
      constant: (logger: unknown) => () => logger,
      turnChannel, openTurnInput, decodeRunPublication,
    }, performWire)
  } catch (error) {
    return () => { throw error }
  }
}

export function runInlineAgentHost(options: RunAgentOptions): AsyncIterable<AgentRunEvent> {
  return pullBatches<AgentRunEvent>(directPort<AgentRunEvent>(options, "Agent"))
}

export function runTurnHost(options: RunTurnOptions): AsyncIterable<AgentEvent> {
  return pullBatches<AgentEvent>(directPort<AgentEvent>(options, "Turn"))
}

export async function deliverTurnHost(options: RunTurnOptions, receive: (event: AgentEvent) => Promise<void>) {
  return directPort<AgentEvent>(options, "Turn")(async batch => {
    for (const event of batch) await receive(event)
    return true
  }, true)
}
