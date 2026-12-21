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
import { runProfile } from "./run-profiles.ts"
import { turnCatalog, pinTurnCatalog } from "./run-turn-policy.ts"
import { turnRequest, toolSchema, turnTrace, turnFlags } from "./run-request.ts"
import { contextRegistrations } from "./run-context-section.ts"
import { turnHooks } from "./run-hook-facts.ts"
import { toolPolicyRegistrations, toolRegistrations } from "./run-registrations.ts"
import { hookTiming } from "./run-hook-timing.ts"
import type { TurnEngine } from "./run-ports.ts"
import { programQuestion } from "./run-program-question.ts"
import { captureLifecycle } from "./run-lifecycle-wave.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { runSpillReader } from "./run-spill-reader.ts"
import { workStamp } from "./run-work-clock.ts"
import type { AgentEvent } from "../../agent/loop/types.ts"
import type { RunTurnOptions } from "../../agent/loop/turn/types.ts"
import type { AgentRunEvent, RunAgentOptions } from "../../agent/mode/run-agent.ts"
import { registryTable } from "./run-catalog-capabilities.ts"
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

type Opened = {
  owner: RunTurnOptions["history"]; history: Parameters<TurnEngine["startTurn"]>[1]; engine: TurnEngine
  scope: ReturnType<typeof runAbortScope>; effects: ReturnType<typeof runEffects>
  config: object; ledger?: ReturnType<typeof turnAccounting>; started?: boolean; releaseInput?: () => void
}

function connect(options: RunTurnOptions, opened: Opened) {
  const { owner, history, engine, scope, effects, config, ledger } = opened
  const profile = runProfile()
  const receive = (apply: () => string) => {
    try {
      const packet = decodeRunPublication(apply())
      // Session publication already carries Rust's terminal disposition.
      // Release input before yielding, verify the same exit after delivery.
      if (packet.turnExit !== undefined || packet.failure !== undefined || packet.admissionFailure !== undefined) opened.releaseInput?.()
      if (ledger !== undefined) {
        ledger.publish(packet)
        const failure = packet.failure
        if (failure?.kind === "host-failure") ledger.fail(effects.errors[failure.error], scope.signal.aborted)
      }
      return packet
    } catch (error) {
      ledger?.fail(error, scope.signal.aborted)
      throw error
    }
  }
  return turnChannel(engine, input => receive(() => {
    const packet = engine.startTurn(JSON.stringify({ config, command: { ...input, retainMessages: profile.retainMessages }, terminalOnly: profile.terminalOnly[Number(ledger !== undefined)], responseBytes: options.maxModelResponseBytes }), history)
    opened.started = true
    opened.releaseInput = openTurnInput(owner, engine)
    return packet
  }), receive)
}
type Emit<T> = (batch: readonly T[]) => Promise<boolean>

function directPort<T>(input: RunTurnOptions | RunAgentOptions, purpose: "Turn" | "Agent" = "Turn") {
  try {
    const { value, packet } = captureTurn(input, purpose)
    const pinned = pinTurnCatalog(value.tools)
    return (emit: Emit<T>, sink = false) => effectReceipt<Promise<void>>("openTurn", packet, value, pinned, {
      emit, sink, executeHost, advanceRunSession, endLifecycleEffect, runStamp, defaultTeardownMs, StreamAbortError, deepFreeze, freezePacket,
      getRustRuntime, History, retainedHistoryLimits, sharedRunHistory, runProfile, callerHistorySnapshot, snapshotHooks, registryTable, captureLifecycle, runSpillReader,
      runAbortScope, toolSchema, selfCheckSchema, clarificationSchema, turnRequest, toolRegistrations,
      contextRegistrations, hookTiming, turnHooks, toolPolicyRegistrations, turnIdentity, runSpanId, runTraceId,
      workStamp, turnCatalog, turnFlags, turnTrace, turnAccounting, programQuestion, programGenerations, runEffects,
      constant: (logger: unknown) => () => logger,
      detached: (engine: TurnEngine) => (id: Parameters<NonNullable<TurnEngine["takeDetachedAround"]>>[0]) => {
        if (!engine.takeDetachedAround) throw new Error(runProfile().errors.binding)
        return engine.takeDetachedAround(id)
      },
      connect: (opened: Opened) => connect(value as RunTurnOptions, opened),
    }, performWire)
  } catch (error) {
    return () => { throw error }
  }
}

export function runInlineAgentHost(options: RunAgentOptions): AsyncIterable<AgentRunEvent> {
  return pullBatches<AgentRunEvent>(directPort<AgentRunEvent>(options, "Agent"))
}

export function runTurnHost(options: RunTurnOptions): AsyncIterable<AgentEvent> {
  return pullBatches<AgentEvent>(directPort<AgentEvent>(options))
}

export async function deliverTurnHost(options: RunTurnOptions, receive: (event: AgentEvent) => Promise<void>) {
  return directPort<AgentEvent>(options)(async batch => {
    for (const event of batch) await receive(event)
    return true
  }, true)
}
