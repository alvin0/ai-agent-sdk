import { sessionFlow } from "./session-flow.ts"
import type { ModelToolSchema, ToolSchema } from "../../contract/index.ts"
import type { AgentCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { expireReleaseActive, type SessionTransport } from "./run-leases.ts"
export type { SessionTransport } from "./run-leases.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { retainedCheckpoint, detachedMemory, states, closed, historyExposed, memoryExposed, observerRuns, finishDrive, type SessionState } from "./run-session-lease.ts"
export { experimentalSessionSnapshot, resetExperimentalSession, cancelOwnedSession, closeExperimentalSession, trackSessionObserver,
  experimentalSessionIdle, experimentalSessionOutcome, experimentalSessionRunning } from "./run-session-lease.ts"
import { hostError, installManagedOptions, opening, installSessionBindings, sessionBinding, sessionDiagnostics, sessionProfile } from "./session-bindings.ts"
import { sessionChannel } from "./run-channels.ts"
import { type RunCapabilities, sessionTimers, workerTiming, workerTools } from "./run-capabilities.ts"
import { sessionRequest, toolSchema, sessionTrace, invocationContext, sessionFlags } from "./run-request.ts"
import { sessionConfig } from "./run-configuration.ts"
import type { EngineSession } from "./run-ports.ts"
import { captureResumedSkillActivations } from "./agent-session-skills.ts"
import { discoverRunSkills } from "./run-skill-discovery.ts"
import { programQuestion } from "./run-program-question.ts"
import { programConfig } from "./run-program-capabilities.ts"
import { programGenerations } from "./run-program-host.ts"
import { runSpillReader } from "./run-spill-reader.ts"
import { messageOwners, modelRequestLimit, programRequestWidths } from "./run-model-input.ts"
import { sessionSystemInstructions } from "./agent-session-system-instructions.ts"
import { ownedMemoryStore } from "./run-memory-store-effect.ts"
import type { RuntimeCompactionOutcome, RuntimeSessionConfiguration, RuntimeSessionRunHandle } from "./agent-session-runtime-binding.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { isGeneratedControl } from "../../agent/tool/generated-control.ts"

import { programCallbacks, registryTable } from "./run-catalog-capabilities.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import { validateSessionSnapshot } from "../../agent/define/session/validation.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import { resolveCompactionConfig } from "../../agent/memory/compaction-config.ts"
import type { CompactionResult } from "../../agent/memory/compaction.ts"
import { AgentMemory } from "../../agent/memory/memory.ts"
import { canonicalHistoryEntries, History } from "../../agent/history/history.ts"
import type { AgentInvocationOptions, AgentInput, AgentResponse, AgentResumeSessionOptions, AgentSessionOptions, AgentSessionSnapshot, AgentSessionTeamPort } from "../../agent/session-contract.ts"

import { observationStart } from "./run-observation-effects.ts"
import { memberIdentity, runSpanId, runTraceId, turnIdentity } from "./run-entropy.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { agentPolicy } from "./agent-policy.ts"
import { linkedHistory } from "./run-engine-history.ts"
import { sharedRunHistory } from "./run-history-handle.ts"
import { sharedRunMemory } from "./run-memory-handle.ts"
import { linkedMemory } from "./run-engine-memory.ts"
import { consumeWithObserver } from "./run-engine-observer.ts"
import { runEffects, sessionSources } from "./run-engine-effects.ts"
import { streamDelivery } from "./run-engine-stream.ts"
import { admitInvocation, retainAdmission, sessionInputs } from "./run-engine.ts"
import { captureLifecycle } from "./run-lifecycle-wave.ts"
import { type SessionStart, type RunEffects, type Publication, driveRunSession, openRunObservation } from "./run-host-executor.ts"
import { historyPacketMarker } from "./run-engine-history-packet.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { performCompaction, performRuntimeCompaction } from "./run-engine-compaction.ts"


export type { SessionData } from "./run-ports.ts"

export interface CapturedState {
  lifecycle?: AdmissionCallbacks | undefined
  resumed?: boolean | undefined
  memory?: AgentSessionSnapshot["memory"] | undefined
  history?: AgentSessionSnapshot["history"] | undefined
}

// Keep the capability bag lazy. Several host modules import the session facade.
function capabilities() {
  return {
    AgentMemory, History, canonicalHistoryEntries, states, closed, historyExposed, memoryExposed,
    observerRuns, teamGrants: new WeakMap(), sessionInputs, sessionProfile, hostError, sessionDiagnostics,
    opening, installSessionBindings, installManagedOptions, admitInvocation, retainAdmission, sessionBinding,
    validateSessionSnapshot, captureResumedSkillActivations, captureLifecycle, sessionConfig,
    ownedSessionBroker, maintenanceConfig, managedSkills, sessionSystemInstructions, resolveCompactionConfig,
    isGeneratedControl, registryTable, runSpillReader, sharedRunHistory, sharedRunMemory, linkedMemory,
    linkedHistory, retainedCheckpoint, detachedMemory, expireReleaseActive, finishDrive, agentPolicy,
    runAbortScope, streamDelivery, consumeWithObserver, discoverRunSkills, performRuntimeCompaction,
    runTraceId, runSpanId, memberIdentity, turnIdentity, toolSchema, selfCheckSchema, clarificationSchema,
    sessionRequest, sessionTrace, invocationContext, sessionFlags, programQuestion, programConfig,
    programGenerations, programCallbacks, modelRequestLimit, programRequestWidths,
    ownedMemoryStore, sessionSources,
    observationStart, historyPacketMarker, deepFreeze, performCompaction,
    finishDeferred, bindEffects, existingLease, slotIdentity, slotContext, driveInputs, transport,
    async adopt(call: () => unknown) { return call() },
    async follow(start: () => unknown, resume: () => unknown) { await start(); return resume() },
    queue(attached: object, empty: string) {
      return { attached, take: () => empty, close() {} }
    },
  }
}

// These projections only read live fields in their original order. Rust selects
// the lease and the optional capabilities before invoking the projections.
function existingLease(owner: AgentSession, state: SessionState, inputs: ReturnType<typeof sessionInputs>,
  config: (RuntimeSessionConfiguration & { lifecycleTracker?: unknown }) | undefined,
  flags: object, overlay: boolean) {
  return { closed: closed.has(owner), foreign: owner.currentHistory.entries !== canonicalHistoryEntries,
    existing: !!state, sealed: state.sealed, running: owner.isRunning, trace: inputs.traceId !== undefined,
    ...flags, team: state.team,
    active: state.active !== undefined, observer: observerRuns.has(owner), external: state.externalTeamInstructions === true, overlay,
    storage: config?.ownedMemoryStore !== undefined, bound: state.bound === true, tracker: config?.lifecycleTracker !== undefined,
    tracking: state.tracking !== undefined, oneShot: config?.oneShot === true, pending: state.pendingSkills !== undefined,
    skills: state.hasSkills, lifecycle: !!state.lifecycle }
}

interface Drive {
  owner: AgentSession; state: SessionState; definition: AgentDefinition; options: AgentSessionOptions
  invocation: AgentInvocationOptions; configuration?: RuntimeSessionConfiguration; profile: ReturnType<typeof sessionProfile>
  inputs: ReturnType<typeof sessionInputs>; request: ReturnType<typeof sessionRequest>; tools: SessionState["tools"]
  runId: string; ids: ReturnType<typeof memberIdentity>; forced?: string; observation: RunCapabilities["observation"]
  command: SessionStart; effects: RunEffects; scope: { signal: AbortSignal }; run: import("./session-bindings.ts").RunBinding
  stream?: { notify: RunCapabilities["notifyProgramStream"]; sealing: AbortSignal; events: Parameters<SessionTransport["drive"]>[3] }
}
function driveInputs(d: Drive) {
  d.definition = d.owner.definition
  d.options = d.owner.options
  const inputs = sessionInputs(d.options)
  return Object.assign(d, { inputs, team: inputs.team, tools: d.state.tools, profile: sessionProfile(d.owner) })
}
function bindEffects(d: Drive, model: ReturnType<typeof invocationContext>, slots: RunCapabilities) {
  messageOwners.set(d.request, d.state.engine)
  return runEffects(d.inputs.registry, d.request, d.tools, model, undefined, slots, d.ids.firstModel)
}
function finishDeferred(d: Drive, publish: (p: Publication) => void) {
  return finishDrive(d.owner, d.state, d.effects, d.scope.signal, d.run.success,
    () => d.state.drive(d.command, d.effects, publish, d.stream?.events))
}
function slotIdentity(d: Drive, slots: RunCapabilities) {
  const { owner, options, ids } = d
  Object.assign(slots, { runId: d.runId, traceId: ids.reportTraceId, parentSpanId: ids.parentSpanId,
    conversationId: owner.conversationId, agentId: d.definition.id, forcedSystem: d.forced,
    hooks: options.hooks, policies: options.interceptors })
  workerTools(owner, slots)
  workerTiming(owner, slots)
  slots.publishEvents = d.run.publish
  slots.notifyProgramStream = d.stream?.notify
  slots.validateOutput = d.invocation.validateOutput
}
function slotContext(d: Drive, slots: RunCapabilities, userInput: RunCapabilities["userInput"], maintain: RunCapabilities["maintain"]) {
  Object.assign(slots, { userInput, observation: d.observation, logger: d.configuration?.logger, sealing: d.stream?.sealing,
    contextSections: d.owner.contextSections, contextScope: { agentId: d.definition.id, conversationId: d.owner.conversationId },
    hasNativeTools: d.profile.hasNativeTools, maintain })
  sessionTimers(d.owner, slots)
}

function flow<T>(method: string, ...args: unknown[]): T {
  return sessionFlow(capabilities, method, ...args)
}

function transport(engine: EngineSession): SessionTransport {
  return {
    engine,
    drive: (input, effects, publish, events) => driveRunSession(sessionChannel(engine, events), input, effects, publish),
    openObserved(input, effects, publish, events) {
      const session = sessionChannel(engine, events)
      const [traceId, initial] = openRunObservation(session, input, effects)
      return { traceId, run: () => driveRunSession(session, input, effects, publish, initial) }
    },
  }
}

export function ownedSessionSystem(owner: AgentSession, instructions?: string, includeSkills?: boolean): string {
  return flow("system", owner, instructions, includeSkills)
}
export function compactionPolicy(owner: AgentSession): AgentCompactionConfig | false {
  return flow("compaction", owner)
}
export function ownedSessionBroker(owner: AgentSession): AgentSessionOptions["userInput"] {
  return flow("broker", owner)
}
export function maintenanceConfig(owner: AgentSession): { auto: AgentCompactionConfig["auto"]; pressureRetries: number; overflowRetries: number } | undefined {
  return flow("maintenance", owner)
}
export function managedSkills(owner: AgentSession, tools: readonly ToolDefinition[]): (string | null)[] | undefined {
  return flow("skills", owner, tools)
}
export function selectToolSlots(tools: readonly ToolDefinition[], slots?: readonly number[]): readonly ToolDefinition[] {
  return flow("select", tools, slots)
}
export function sessionHooks(lead: AgentSession): SessionState["lifecycle"] {
  return flow("hooks", lead)
}
export function inheritedWorkerTools(lead: AgentSession): readonly ToolDefinition[] {
  return flow("inherit", states.get(lead))
}
export function captureWorkerSession(owner: AgentSession, restored?: CapturedState): { tools: readonly ToolDefinition[]; lifecycle: SessionState["lifecycle"]; configuration: ReturnType<typeof sessionConfig> } {
  return flow("capture", owner, restored)
}
export function restoreExperimentalSession(definition: AgentDefinition, options: AgentResumeSessionOptions, create: (options: AgentSessionOptions) => AgentSession): AgentSession | undefined {
  return flow("restore", definition, options, create)
}
export function attachTeamSession(owner: AgentSession, admit: (configuration: unknown) => SessionTransport): void {
  return flow("attach", owner, admit)
}
export function exposeTeamSessionOptions(owner: AgentSession, team: AgentSessionTeamPort, name: string, instructions: string): void {
  return flow("expose", owner, team, name, instructions)
}
export function experimentalSessionCompact(owner: AgentSession, invocation?: AgentInvocationOptions): Promise<CompactionResult | null> {
  return flow("compact", owner, invocation)
}
export function compactOwnedRuntimeSession(owner: AgentSession, invocation: AgentInvocationOptions, configuration?: RuntimeSessionConfiguration): Promise<RuntimeCompactionOutcome> {
  return flow("runtimeCompact", owner, invocation, configuration)
}
export function experimentalSessionRun(owner: AgentSession, input: AgentInput | undefined, invocation: AgentInvocationOptions): Promise<AgentResponse> {
  return flow("run", owner, input, invocation)
}

export function streamOwnedRuntimeSession(owner: AgentSession, input: AgentInput | undefined, invocation: AgentInvocationOptions,
  configuration: RuntimeSessionConfiguration | undefined, additionalInstructions?: string): RuntimeSessionRunHandle | undefined {
  return flow("runtimeStream", owner, input, invocation, configuration, additionalInstructions)
}
export function experimentalSessionStream(owner: AgentSession, input: AgentInput | undefined, invocation?: AgentInvocationOptions, additionalInstructions?: string, configuration?: RuntimeSessionConfiguration): RuntimeSessionRunHandle {
  return flow("stream", owner, input, invocation, additionalInstructions, configuration)
}
export function modelSurface(owner: AgentSession, callable: readonly ToolDefinition[], native?: AgentDefinition["nativeTools"]): { schemas: ToolSchema[]; staticSchemaCount: number; modelTools: ModelToolSchema[] } {
  return flow("surface", owner, callable, native)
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
