import { requestTool } from "./run-engine-model.ts"
import { sessionFlow } from "./session-flow.ts"
import { driveFrame } from "./drive-frame.ts"
import { memberRequest, memberTrace } from "./run-request.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { openWorkerObservation } from "./run-worker-observation.ts"
import { freezePacket } from "./freeze-packet.ts"
import { AgentRunError } from "../../agent/accounting/error.ts"
import { StreamAbortError } from "../../agent/loop/turn/cancellation.ts"
import { AgentSdkError } from "../../errors/agent-sdk-error.ts"
import type { AgentCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { expireReleaseActive, type SessionTransport } from "./run-leases.ts"
export type { SessionTransport } from "./run-leases.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { expireUnregister, expireReleaseEffects, expireFreeSession, type SessionState } from "./run-leases.ts"
import { sessionActivationSnapshot } from "./agent-session-hooks.ts"
import { waitForHost } from "./run-host-executor.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import { hostError, sessionDiagnostics } from "./session-bindings.ts"
import { sessionChannel } from "./run-channels.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { sessionRequest, toolSchema, sessionTrace, invocationContext } from "./run-request.ts"
import { sessionConfig } from "./run-configuration.ts"
import type { EngineSession } from "./run-ports.ts"
import { captureResumedSkillActivations } from "./agent-session-skills.ts"
import { prepareSkills } from "./agent-session-skills.ts"
import { admitEntry } from "./run-program-capabilities.ts"
import { programGenerations } from "./run-program-host.ts"
import { spillReader } from "./run-spill-reader.ts"
import { messageOwners, modelRequestLimit, programRequestWidths } from "./run-model-input.ts"
import { sessionSystemInstructions } from "./agent-session-system-instructions.ts"
import { ownedMemoryStore } from "./run-memory-store-effect.ts"
import type { RuntimeCompactionOutcome, RuntimeSessionConfiguration,
  RuntimeSessionRunHandle } from "./agent-session-runtime-binding.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { isGeneratedControl, markValidatedControl } from "../../agent/tool/generated-control.ts"

import { registryTable } from "./run-catalog-capabilities.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import { validateSessionSnapshot } from "../../agent/define/session/validation.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import { resolveCompactionConfig } from "../../agent/memory/compaction-config.ts"
import type { CompactionResult } from "../../agent/memory/compaction.ts"
import { AgentMemory } from "../../agent/memory/memory.ts"
import { canonicalHistoryEntries, History } from "../../agent/history/history.ts"
import type { AgentInvocationOptions, AgentInput, AgentResponse, AgentResumeSessionOptions, AgentSessionOptions,
  AgentSessionSnapshot, AgentSessionTeamPort } from "../../agent/define/session-contract.ts"

import { observationScope, observationStart, runObservationEffects } from "./run-observation-effects.ts"
import { safeErrorRecord } from "../../observation/index.ts"
import { memberIdentity, runSpanId, runTraceId, turnIdentity } from "./run-entropy.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { agentPolicy } from "./agent-policy.ts"
import { linkedHistoryHost } from "./run-engine-history.ts"
import { snapshotHooks } from "./run-turn-snapshot.ts"
import { callerHistorySnapshot, callerJournal, sharedRunHistory } from "./run-history-handle.ts"
import { memoryHandles } from "./run-memory-handle.ts"
import { linkedMemory, callerMemory } from "./run-engine-memory.ts"
import { consumeWithObserver } from "./run-engine-observer.ts"
import { runEffects } from "./run-engine-effects.ts"
import { publisher, streamDelivery } from "./run-engine-stream.ts"
import { admissionHost } from "./run-engine.ts"
import { sessionHooks as hookFacts } from "./run-hook-facts.ts"
import { toolPolicyRegistrations } from "./run-registrations.ts"
import { captureLifecycle, performLifecycleWave } from "./run-lifecycle-wave.ts"
import { driveRunSession, openRunObservation } from "./run-host-executor.ts"
import { historyPacketMarker } from "./run-engine-history-packet.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { runStamp } from "./run-model-io.ts"
import { runModelCursor } from "./run-model-cursor.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { estimateUsage } from "./run-usage-estimator.ts"
import { retainSummaryReplay } from "./encoded-run-history.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import { modelCompactionBudget } from "../../agent/memory/compaction-budget.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import { waitForSettlement } from "../../async/index.ts"
import { ModelError } from "../../errors/model-error.ts"

export type { SessionData } from "./run-ports.ts"

export interface CapturedState {
  lifecycle?: AdmissionCallbacks | undefined
  resumed?: boolean | undefined
  memory?: AgentSessionSnapshot["memory"] | undefined
  history?: AgentSessionSnapshot["history"] | undefined
}

export const states = new WeakMap<AgentSession, SessionState>()
export const observerRuns = new WeakMap<AgentSession, Promise<AgentResponse>>()
export const memoryExposed = new WeakSet<AgentSession>()
export const historyExposed = new WeakSet<AgentSession>()
export const closed = new WeakSet<AgentSession>()

/** What a session is busy with, one bit each. Only Rust says what that means for the next operation. */
function standing(owner: AgentSession, { sealed, active }: SessionState) {
  return Number(Boolean(sealed)) | Number(active !== undefined) << 1 | Number(closed.has(owner)) << 2
    | Number(observerRuns.has(owner)) << 3
}

function end(owner: AgentSession, state: SessionState, reason: "close" | "reset" | "error") {
  state.tracking?.tracker.delete(state.tracking.reference)
  expireUnregister(state)
  const current = state.lifecycleRun
  return state.lifecycle && endLifecycleEffect(state.engine, state.lifecycle, reason, owner.conversationId,
    current?.publish, current?.runId)
}

// Rust gets a letter for each value: the first one of its type, or "-" for null.
const kinds = (values: readonly unknown[]) => values.map(value => value === null ? "-" : (typeof value)[0]).join("")
type Rules = (kinds: string) => number

/** The slots from the options and limits of a session. Read each member once: the options first, because a getter can
 * throw. Rust decides from the kinds which rules apply. */
function ownerSlots(owner: AgentSession, rules: Rules) {
  const { approvals, spillStore, usagePolicy, toolErrorRendering, ledgerLimits } = owner.options
  const { maxTurnDurationMs, maxTotalTokens, toolTeardownTimeoutMs, teardownTimeoutMs, maxModelStreamEvents,
    maxModelResponseBytes } = owner.runtimeLimits
  const flags = rules(kinds([toolErrorRendering, maxTurnDurationMs, maxTotalTokens, ledgerLimits,
    maxModelStreamEvents, maxModelResponseBytes]))
  return { approvals, spillStore, usagePolicy,
    renderToolError: (flags & 1) === 0 ? undefined : toolErrorRendering as RunCapabilities["renderToolError"],
    workTime: (flags & 2) !== 0, requiresReport: (flags & 4) !== 0, exactStreamLimit: (flags & 8) !== 0,
    toolTeardownMs: toolTeardownTimeoutMs, modelTeardownMs: teardownTimeoutMs }
}

interface PreparedDrive {
  callbackFacts?: object
  owner: AgentSession
  runId: string
  state: SessionState
  definition: AgentDefinition
  profile: { hasNativeTools: boolean }
  context: { trailingSchemas: number | undefined }
  grant: { run: { publish: boolean } }
  invocation: AgentInvocationOptions
  configuration: { logger?: RunCapabilities["logger"] } | undefined
  stream: { notify: RunCapabilities["notifyProgramStream"]; sealing: AbortSignal | undefined
    settled: RunCapabilities["listen"] } | undefined
  forced: string | undefined
}
function liveStores({ state, owner }: PreparedDrive) {
  const { history, memory } = state
  const journal = history && callerJournal(history)
  const records = callerMemory(memory)
  if (state.team || (!journal && !records)) return
  flow("stores", owner, journal ? history : undefined, records ? memory : undefined)
  return { journal, records }
}
function refreshCallbacks(drive: PreparedDrive) {
  const { hooks, interceptors, lifecycleHooks } = drive.owner.options
  const { lifecycle } = drive.state
  const stores = liveStores(drive)
  if (!hooks && !interceptors && !lifecycle && !stores) return
  if (lifecycle && lifecycleHooks) {
    const { callbacks, metadata } = captureLifecycle(lifecycleHooks)
    Object.assign(lifecycle, { callbacks, metadata })
  }
  drive.callbackFacts = {
    ...stores, hooks: hookFacts(drive.owner),
    toolPolicy: toolPolicyRegistrations(interceptors), lifecycle: lifecycle?.metadata,
  }
}

/** Copy the slots of a run in one step. Rust adds the callbacks that the run needs. */
function runSlots(drive: PreparedDrive,
  traceId: RunCapabilities["traceId"], parentSpanId: RunCapabilities["parentSpanId"],
  memory: { store: RunCapabilities["memoryStore"] } | undefined, observation: RunCapabilities["observation"],
  userInput: RunCapabilities["userInput"], rules: Rules): RunCapabilities {
  refreshCallbacks(drive)
  const { owner, definition, stream } = drive
  const { conversationId, options } = owner
  return {
    runId: drive.runId, traceId, parentSpanId, conversationId, agentId: definition.id, forcedSystem: drive.forced,
    trailingSchemas: drive.context.trailingSchemas, lifecycle: drive.state.lifecycle, memoryStore: memory?.store,
    managedControl: undefined, programHost: undefined, captureRequestCatalog: undefined,
    discoverSkills: undefined, prepareToolSources: undefined, maintain: undefined,
    hooks: invocationHooks(options, drive.state.history), policies: options.interceptors, ...ownerSlots(owner, rules),
    publishEvents: drive.grant.run.publish, notifyProgramStream: stream?.notify,
    validateOutput: drive.invocation.validateOutput, userInput, observation, logger: drive.configuration?.logger,
    sealing: stream?.sealing, listen: stream?.settled, contextSections: owner.contextSections,
    // The caller owns the definition. The context has its own read of the id.
    contextScope: { agentId: definition.id, conversationId: owner.conversationId },
    hasNativeTools: drive.profile.hasNativeTools,
  }
}

function invocationHooks({ hooks, history: original }: AgentSessionOptions, history = original) {
  const snapshot = history && callerHistorySnapshot(history)
  return snapshot ? snapshotHooks(hooks, snapshot) : hooks
}

function workerCapabilities() {
  return {
    workerSlots(owner: AgentSession, ids: ReturnType<typeof memberIdentity>,
      member: Pick<RunCapabilities, "agentId" | "conversationId">,
      driver: { native: boolean; publish: boolean }, observation: RunCapabilities["observation"]) {
      return { runId: ids.runId, traceId: ids.reportTraceId, parentSpanId: ids.parentSpanId,
        conversationId: member.conversationId, agentId: member.agentId,
        hasNativeTools: driver.native, publishEvents: driver.publish, observation,
        contextSections: owner.contextSections, hooks: invocationHooks(owner.options),
        policies: owner.options.interceptors,
        discoverSkills: undefined, programHost: undefined, captureRequestCatalog: undefined, trailingSchemas: undefined,
        managedControl: undefined, lifecycle: undefined }
    },
    workerOptions(slots: RunCapabilities, broker: RunCapabilities["userInput"],
      member: Pick<RunCapabilities, "agentId" | "conversationId">, maintain: RunCapabilities["maintain"],
      owner: AgentSession, rules: Rules) {
      Object.assign(slots, ownerSlots(owner, rules))
      slots.userInput = broker
      slots.contextScope = { agentId: member.agentId, conversationId: member.conversationId }
      slots.maintain = maintain
      return slots
    },
  }
}

// Keep the capability bag lazy. Several host modules import the session facade.
function capabilities() {
  return {
    driveFrame, end, expireFreeSession, waitForHost, sessionActivationSnapshot,
    abortAndDrain(active: NonNullable<SessionState["active"]>, reason: unknown) {
      active.controller.abort(reason)
      return active.done.then(() => {}, () => {})
    },
    retire(state: SessionState, reason: string) {
      state.active?.controller.abort(new Error(reason))
      expireReleaseActive(state)
    },
    storeCheckpoint(state: SessionState) {
      const checkpoint = state.engine.closedCheckpoint()
      state.checkpoint = checkpoint.slice(1)
      state.detachedUnanswered = checkpoint[0] === "1"
    },
    project(owner: AgentSession, version: number, contents: object, extra?: object) {
      return deepFreeze({ version, conversationId: owner.conversationId, agentId: owner.definition.id, ...contents,
        ...extra })
    },
    AgentMemory, callerMemory, History, canonicalHistoryEntries, states, closed, historyExposed, memoryExposed,
    observerRuns, standing, teamGrants: new WeakMap(), hostError, sessionDiagnostics,
    ...admissionHost(),
    validateSessionSnapshot, captureResumedSkillActivations, captureLifecycle, sessionConfig,
    ownedSessionBroker, maintenanceConfig, managedSkills, sessionSystemInstructions, resolveCompactionConfig,
    isGeneratedControl, registryTable, spillReader, callerJournal, sharedRunHistory, memoryHandles, linkedMemory,
    linkedHistoryHost, expireReleaseActive, expireReleaseEffects, diagnosticErrorCode, agentPolicy,
    runAbortScope, publisher, streamDelivery, consumeWithObserver, prepareSkills,
    runTraceId, runSpanId, memberIdentity, driveIdentity, toolSchema,
    sessionRequest, sessionTrace, invocationContext, selfCheckSchema, clarificationSchema, handles, projectCallable,
    programRequestWidths, markValidatedControl, admitEntry,
    programGenerations, modelRequestLimit,
    ownedMemoryStore, observationStart, runObservationEffects, observationScope, safeErrorRecord,
    historyPacketMarker, deepFreeze,
    runStamp, runModelCursor, applyEffects, estimateUsage, retainSummaryReplay, LifecycleHookStop, performLifecycleWave,
    modelCompactionBudget, snapshotUnsettledModelCall, waitForSettlement, ModelError,
    memberRequest, memberTrace, requestTool, queueBindings, openWorkerObservation, freezePacket,
    AgentSdkError, AgentRunError,
    StreamAbortError,
    findTool: (tools: ToolDefinition[], name: string) => tools.find(tool => tool.name === name),
    toolNames: (order: string[], groups: Record<string, ToolDefinition[]>) => order.flatMap(key => groups[key]!).map(
      tool => tool.name),
    snapshot: (tools: ToolDefinition[]) => [...tools],
    combine: (base: object, extra: object) => ({ ...base, ...extra }),
    ...workerCapabilities(), runSlots,
    messageOwners, get runEffects() { return runEffects }, transport,
    ignore() {},
    async adopt(call: () => unknown) { return call() },
    async follow(start: () => unknown, resume: () => unknown) { await start(); return resume() },
    queue(attached: object, empty: string) {
      return { attached, take: () => empty, close() {} }
    },
  }
}

function handles<T>(items: readonly T[]) {
  const values = new Array<T>(items.length)
  for (let i = 0; i < values.length; i++) values[i] = items[i]!
  return values
}

export function projectCallable<T, S>(tools: readonly T[], schema: (tool: T) => S) {
  const result: S[] = []
  for (const tool of handles(tools)) result.push(schema(tool))
  return result
}

function driveIdentity() {
  const ids = turnIdentity()
  return { traceId: ids.runId, reportTraceId: ids.traceId, parentSpanId: ids.spanId, firstModel: ids.firstModel }
}

export function flow<T>(method: string, ...args: unknown[]): T {
  return sessionFlow(capabilities, method, ...args)
}

function transport(engine: EngineSession): SessionTransport {
  return {
    engine,
    drive: (input, effects, publish, events) => driveRunSession(sessionChannel(engine, events), input, effects,
      publish),
    openObserved(input, effects, publish, events) {
      const session = sessionChannel(engine, events)
      const [traceId, initial] = openRunObservation(session, input, effects)
      return { traceId, run: () => driveRunSession(session, input, effects, publish, initial) }
    },
  }
}

export function ownedSessionBroker(owner: AgentSession): AgentSessionOptions["userInput"] {
  return flow("broker", owner)
}
export function maintenanceConfig(owner: AgentSession): { auto: AgentCompactionConfig["auto"]; pressureRetries: number;
  overflowRetries: number } | undefined {
  return flow("maintenance", owner)
}
export function managedSkills(owner: AgentSession, tools: readonly ToolDefinition[]): (string | null)[] | undefined {
  return flow("skills", owner, tools)
}
export function sessionHooks(lead: AgentSession): SessionState["lifecycle"] {
  return flow("hooks", lead)
}
export function captureWorkerSession(owner: AgentSession, restored?: CapturedState): { tools: readonly ToolDefinition[];
  lifecycle: SessionState["lifecycle"]; configuration: ReturnType<typeof sessionConfig> } {
  return flow("capture", owner, restored)
}
export function restoreExperimentalSession(definition: AgentDefinition, options: AgentResumeSessionOptions,
  create: (options: AgentSessionOptions) => AgentSession): AgentSession | undefined {
  return flow("restore", definition, options, create)
}
export function attachTeamSession(owner: AgentSession, admit: (configuration: unknown) => SessionTransport): void {
  return flow("attach", owner, admit)
}
export function exposeTeamSessionOptions(owner: AgentSession, team: AgentSessionTeamPort, name: string,
  instructions: string): void {
  return flow("expose", owner, team, name, instructions)
}
export function experimentalSessionCompact(owner: AgentSession,
  invocation?: AgentInvocationOptions): Promise<CompactionResult | null> {
  return flow("compact", owner, invocation)
}
export function compactOwnedRuntimeSession(owner: AgentSession, invocation: AgentInvocationOptions,
  configuration?: RuntimeSessionConfiguration): Promise<RuntimeCompactionOutcome> {
  return flow("runtimeCompact", owner, invocation, configuration)
}
export function experimentalSessionRun(owner: AgentSession, input: AgentInput | undefined,
  invocation: AgentInvocationOptions): Promise<AgentResponse> {
  return flow("run", owner, input, invocation)
}

export function streamOwnedRuntimeSession(owner: AgentSession, input: AgentInput | undefined,
  invocation: AgentInvocationOptions,
  configuration: RuntimeSessionConfiguration | undefined, additionalInstructions?: string): RuntimeSessionRunHandle
    | undefined {
  return flow("runtimeStream", owner, input, invocation, configuration, additionalInstructions)
}
export function experimentalSessionStream(owner: AgentSession, input: AgentInput | undefined,
  invocation?: AgentInvocationOptions, additionalInstructions?: string,
  configuration?: RuntimeSessionConfiguration): RuntimeSessionRunHandle {
  return flow("stream", owner, input, invocation, additionalInstructions, configuration)
}
export function experimentalSessionHistory(owner: AgentSession): History | undefined {
  return flow("history", owner)
}
export function experimentalInject(owner: AgentSession, input: AgentInput): number {
  return flow("inject", owner, input)
}
export function experimentalUnansweredInput(owner: AgentSession): boolean | undefined {
  return flow("unanswered", owner)
}
export function experimentalSessionMemory(owner: AgentSession): AgentMemory | undefined {
  return flow("memory", owner)
}

export function resetExperimentalSession(owner: AgentSession, renew: () => void): void { flow("reset", owner, renew) }
export function cancelOwnedSession(owner: AgentSession, reason?: unknown): Promise<void> | undefined {
  return flow("cancel", owner, reason)
}
export function closeExperimentalSession(owner: AgentSession): Promise<void> | undefined {
  return flow("close", owner)
}
export function trackSessionObserver(owner: AgentSession, observer: AgentInvocationOptions["onEvent"],
  result: Promise<AgentResponse>): Promise<AgentResponse> {
  return flow("observe", owner, observer, result)
}
export function experimentalSessionIdle(owner: AgentSession, signal?: AbortSignal): Promise<void> | undefined {
  return flow("idle", owner, signal)
}
export function experimentalSessionOutcome(owner: AgentSession): AgentResponse["outcome"] | undefined {
  return states.get(owner)?.outcome
}
/** Whether a session has a run now. A team asks this for each new worker. */
export const hasRun = (owner: AgentSession): boolean =>
  observerRuns.has(owner) || states.get(owner)?.active !== undefined
export function experimentalSessionRunning(owner: AgentSession): boolean | undefined {
  return flow("running", owner)
}
export function experimentalSessionSnapshot(owner: AgentSession): AgentSessionSnapshot | undefined {
  return flow("checkpoint", owner)
}
