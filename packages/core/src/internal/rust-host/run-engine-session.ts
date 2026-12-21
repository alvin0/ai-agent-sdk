import { performWire } from "./host-executor.ts"
import type { ModelToolSchema, ToolSchema } from "../../contract/index.ts"
import type { AgentCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { expireReleaseActive, type SessionTransport } from "./run-leases.ts"
export type { SessionTransport } from "./run-leases.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import { retainedCheckpoint, detachedMemory, states, closed, historyExposed, memoryExposed, observerRuns, finishDrive, type SessionState } from "./run-session-lease.ts"
export { experimentalSessionSnapshot, resetExperimentalSession, cancelOwnedSession, closeExperimentalSession, trackSessionObserver,
  experimentalSessionIdle, experimentalSessionOutcome, experimentalSessionRunning } from "./run-session-lease.ts"
import { type Diagnostic, hostError, installManagedOptions, opening, installSessionBindings, type OpenReceipt, type TeamGrant, type RunBinding, sessionBinding, sessionDiagnostics, sessionProfile } from "./session-bindings.ts"
import { sessionChannel } from "./run-channels.ts"
import { type RunCapabilities, sessionTimers, workerTiming, workerTools } from "./run-capabilities.ts"
import { sessionRequest, toolSchema, sessionTrace, invocationContext, sessionFlags } from "./run-request.ts"
import { sessionConfig } from "./run-configuration.ts"
import type { EngineSession } from "./run-ports.ts"
import type { SessionLifecycleTracker } from "../../agent/hooks/session.ts"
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
import type { ToolRegistry } from "../../agent/tool/registry.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import { validateSessionSnapshot } from "../../agent/define/session/validation.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import { resolveCompactionConfig } from "../../agent/memory/compaction-config.ts"
import type { CompactionResult } from "../../agent/memory/compaction.ts"
import { AgentMemory } from "../../agent/memory/memory.ts"
import { canonicalHistoryEntries, History, type HistorySnapshot } from "../../agent/history/history.ts"
import type { AgentInvocationOptions, AgentInput, AgentResponse, AgentResumeSessionOptions, AgentSessionOptions, AgentSessionSnapshot, AgentSessionTeamPort } from "../../agent/session-contract.ts"

import { observationStart } from "./run-observation-effects.ts"
import { memberIdentity, runSpanId, runTraceId, turnIdentity } from "./run-entropy.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { agentPolicy } from "./agent-policy.ts"
import { linkedHistory, type SessionHistoryPort } from "./run-engine-history.ts"
import { sharedRunHistory } from "./run-history-handle.ts"
import { sharedRunMemory, type MemoryHandle } from "./run-memory-handle.ts"
import { linkedMemory, type SessionMemoryPort } from "./run-engine-memory.ts"
import { consumeWithObserver } from "./run-engine-observer.ts"
import { runEffects, sessionSources } from "./run-engine-effects.ts"
import { streamDelivery, type RunEventsHandle } from "./run-engine-stream.ts"
import { admitInvocation, retainAdmission, sessionInputs } from "./run-engine.ts"
import { captureLifecycle } from "./run-lifecycle-wave.ts"
import { driveRunSession, openRunObservation, type Publication, type SessionStart } from "./run-host-executor.ts"
import { historyPacketMarker } from "./run-engine-history-packet.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { performCompaction, performRuntimeCompaction } from "./run-engine-compaction.ts"


export type { SessionData } from "./run-ports.ts"

function directSession(
  Engine: new (config: string) => EngineSession,
  history?: SessionHistoryPort, memory?: SessionMemoryPort,
) {
  return (configuration: unknown): SessionTransport => {
    const engine = new Engine(JSON.stringify(configuration))
    if (history) engine.attachHistory!(history)
    if (memory) engine.attachMemory!(memory)
    return {
      engine,
      drive: (input, effects, publish, events) => driveRunSession(sessionChannel(engine, events), input, effects, publish),
      openObserved(input, effects, publish, events) {
        const session = sessionChannel(engine, events)
        const [traceId, initial] = openRunObservation(session, input, effects)
        return {
          traceId,
          run: () => driveRunSession(session, input, effects, publish, initial),
        }
      },
    }
  }
}

export function ownedSessionSystem(owner: AgentSession, instructions?: string, includeSkills = true): string {
  const profile = sessionProfile(owner)
  return renderSystem(owner, instructions, includeSkills ? profile.system.source : profile.restrictedSource)
}

function renderSystem(owner: AgentSession, instructions: string | undefined, source: "owner" | "managed" | "definition") {
  const definition = owner.definition
  const base = source === "owner" ? owner.systemInstructions(instructions)
    : sessionSystemInstructions({ definition, skills: source === "managed" ? owner.skills : undefined, team: undefined })
  return requireRustRuntime().composeSessionSystem(base, sessionProfile(owner).mode,
    definition.commentary, source === "owner" ? undefined : instructions)
}

export function compactionPolicy(owner: AgentSession) {
  switch (sessionProfile(owner).compaction) {
    case "definition": return owner.definition.compaction
    case "disabled": return false as const
    case "session": return resolveCompactionConfig(owner.options.compaction as Exclude<AgentSessionOptions["compaction"], false>)
  }
}

export function ownedSessionBroker(owner: AgentSession) {
  return sessionProfile(owner).broker ? owner.options.userInput : undefined
}

export function maintenanceConfig(owner: AgentSession) {
  if (sessionProfile(owner).compaction === "disabled") return undefined
  const policy = compactionPolicy(owner) as AgentCompactionConfig
  return { auto: policy.auto, pressureRetries: policy.compactionRetries, overflowRetries: policy.maxOverflowRetries }
}

function registeredSessionTools(owner: AgentSession): readonly ToolDefinition[] {
  const additional = owner.options.tools
  const { catalog: source } = sessionProfile(owner)
  if (source === "effective") {
    const catalog = owner.effectiveCatalog()
    const table = registryTable(catalog)
    if (catalog && !table) throw hostError(sessionDiagnostics().catalog)
    return runSpillReader(table ? [...table.values()] : [], owner.options.spillStore)
  }
  const tools = source === "extended" ? owner.definition.tools.concat(additional as readonly ToolDefinition[]) : owner.definition.tools
  return runSpillReader(tools, owner.options.spillStore)
}

export interface CapturedState {
  lifecycle?: AdmissionCallbacks | undefined
  resumed?: boolean | undefined
  memory?: AgentSessionSnapshot["memory"] | undefined
  history?: AgentSessionSnapshot["history"] | undefined
}

export function managedSkills(owner: AgentSession, tools: readonly ToolDefinition[]) {
  if (!sessionProfile(owner).skillControls) return undefined
  return tools.map(tool => isGeneratedControl(tool) ? tool.name : null)
}

export function selectToolSlots(tools: readonly ToolDefinition[], slots?: readonly number[]): readonly ToolDefinition[] {
  if (slots === undefined) return tools
  return slots.map(slot => {
    const tool = tools[slot]
    if (!tool) throw hostError(sessionDiagnostics().toolSlot)
    return tool
  })
}

export function sessionHooks(lead: AgentSession) {
  return states.get(lead)?.lifecycle
}

export function inheritedWorkerTools(lead: AgentSession): readonly ToolDefinition[] {
  const state = states.get(lead)
  if (state === undefined) throw hostError(sessionDiagnostics().lead)
  return state.tools
}

export function captureWorkerSession(owner: AgentSession, restored?: CapturedState) {
  const tools = registeredSessionTools(owner)
  const { lifecycleHooks } = sessionInputs(owner.options)
  const lifecycle = lifecycleHooks === undefined ? undefined : captureLifecycle(lifecycleHooks)
  return {
    tools, lifecycle,
    configuration: sessionConfig(owner, tools, ownedSessionBroker, maintenanceConfig, managedSkills, { lifecycle, ...restored }),
  }
}

const teamGrants = new WeakMap<SessionState, TeamGrant>()
function openInput(owner: AgentSession, sharedHistory: boolean, memoryIdentity: boolean, restored: boolean, team?: object) {
  const { options } = owner
  return opening(owner, {
    history: options.history !== undefined, memory: options.memory !== undefined,
    historyExposed: historyExposed.has(owner), memoryExposed: memoryExposed.has(owner),
    sharedHistory, memoryIdentity, memoryInstance: options.memory instanceof AgentMemory, retention: options.imageRetention !== undefined, restored,
  }, team)
}

function begin(
  owner: AgentSession, admit: (configuration: unknown) => SessionTransport,
  opened: OpenReceipt, resumed?: AgentSessionSnapshot,
): SessionState {
  installSessionBindings(owner, opened)
  if (opened.team && !opened.team.admit) throw hostError(sessionDiagnostics().team)
  const { profile, attachment } = opened
  const exposed = attachment.memory === "defer" ? undefined : owner.memory
  const existingHistory = owner.currentHistory
  const restoredHistory = attachment.historySource === "owner" ? existingHistory.snapshot() : resumed?.history
  const restoredMemory = attachment.memorySource === "owner" ? exposed!.snapshot() : resumed?.memory
  const { tools, lifecycle, configuration } = captureWorkerSession(owner, {
    resumed: resumed === undefined ? undefined : true, memory: restoredMemory, history: restoredHistory,
  })
  const transport = admit(configuration)
  const { source, forced, placeholder, external: externalTeamInstructions } = transport.instructions === undefined ? profile.system : profile.supplied
  const system = externalTeamInstructions ? placeholder : renderSystem(owner, transport.instructions, source)
  const state: SessionState = {
    engine: transport.engine, drive: transport.drive, ...(transport.openObserved && { openObserved: transport.openObserved }),
    system, tools, toolSlots: transport.toolSlots,
    lifecycle,
    hasSkills: profile.skills,
    ...(externalTeamInstructions ? { externalTeamInstructions: true } : {}),
  }
  if (opened.team) teamGrants.set(state, opened.team)
  if (forced) {
    state.forcedSystem = agentPolicy<string>("turnContentSystem", { system, forced: true })
  }
  states.set(owner, state)
  switch (attachment.history) {
    case "shared": state.history = existingHistory; break
    case "mirror": state.history = attachHistory(owner, state, existingHistory); break
    case "defer": break
  }
  switch (attachment.memory) {
    case "share": state.memory = exposed!; state.sharedMemory = true; break
    case "mirror": state.memory = linkedMemory(state.engine, () => detachedMemory(owner, state), exposed!, exposed!.items()); break
    case "defer": break
  }
  return state
}

interface RuntimeBinding {
  deepToolSchema(): string
  userInputToolSchema(interactive: boolean): string
  AgentSessionEngine: new (config: string) => EngineSession
  RunEventsHandle: new (maxEvents: number, maxBytes: number) => RunEventsHandle
  RunHistoryHandle: new (config: string) => SessionHistoryPort
  RunMemoryHandle: MemoryHandle
}

export function restoreExperimentalSession(
  definition: AgentDefinition,
  options: AgentResumeSessionOptions,
  create: (options: AgentSessionOptions) => AgentSession,
): AgentSession | undefined {
  const binding = requireRustRuntime() as unknown as RuntimeBinding
  if (!admitInvocation(definition, options, {}, binding)) return undefined
  const { snapshot, ...config } = options
  validateSessionSnapshot(snapshot, definition.id, definition.skillOptions.maxSkills)
  const owner = create({ ...config, conversationId: snapshot.conversationId })
  const pending = snapshot.skills?.activated.length ? captureResumedSkillActivations(snapshot.skills, owner.skills) : undefined
  const state = begin(owner, directSession(binding.AgentSessionEngine),
    sessionBinding<OpenReceipt>({ open: openInput(owner, false, false, true) }), snapshot)
  if (pending !== undefined) state.pendingSkills = pending
  return owner
}

function sessionError(owner: AgentSession) {
  return hostError(sessionBinding<Diagnostic>({ denial: { closed: closed.has(owner) } }))
}

function enter(owner: AgentSession, options: AgentInvocationOptions, operation: "run" | "stream" | "compact" | "inject",
  configuration?: RuntimeSessionConfiguration, instructions?: string) {
  const binding = requireRustRuntime() as unknown as RuntimeBinding
  const existing = states.get(owner)
  const config = existing?.managedConfiguration ?? owner.options
  const inputs = sessionInputs(config)
  const sharedHistory = owner.currentHistory === config.history
  const memoryInstance = config.memory instanceof AgentMemory
  // A private memory accessor exposes a mirror. Only sample identity on open.
  const memoryIdentity = existing || !memoryInstance ? false : config.memory === owner.memory
  const entry = admitInvocation(owner.definition, config, options, binding, {
    closed: closed.has(owner), foreign: owner.currentHistory.entries !== canonicalHistoryEntries,
    existing: !!existing, sealed: existing?.sealed, running: owner.isRunning, trace: inputs.traceId !== undefined,
    open: existing ? undefined : openInput(owner, sharedHistory, memoryIdentity, false), memoryInstance, memoryIdentity,
    history: sharedHistory, team: existing?.team, runtime: configuration !== undefined,
    stream: operation === "stream", compact: operation === "compact", inject: operation === "inject",
    active: existing?.active !== undefined, observer: observerRuns.has(owner),
    external: existing ? existing.externalTeamInstructions === true : inputs.team !== undefined,
    overlay: instructions !== undefined, storage: configuration?.ownedMemoryStore !== undefined, bound: existing?.bound === true,
    tracker: (configuration as { lifecycleTracker?: SessionLifecycleTracker } | undefined)?.lifecycleTracker !== undefined,
    tracking: existing?.tracking !== undefined, oneShot: configuration?.oneShot === true,
    pending: existing?.pendingSkills !== undefined, skills: existing?.hasSkills,
    lifecycle: existing ? !!existing.lifecycle : inputs.lifecycleHooks !== undefined,
  }, existing, operation)
  if (!entry) return
  const { grant } = entry
  if (grant.busy) return { denial: hostError(grant.busy === "compact" ? sessionDiagnostics().compact : sessionProfile(owner).busy) }
  const memory = grant.memory ? sharedRunMemory(config.memory as AgentMemory, binding.RunMemoryHandle) : undefined
  if (grant.memory && !memory) return
  const history = grant.history ? sharedRunHistory(owner.currentHistory, binding.RunHistoryHandle) : undefined
  if (grant.history && !history) return
  const state = existing ?? begin(owner, directSession(binding.AgentSessionEngine, history, memory), grant.open!)
  retainAdmission(state, config, operation, grant)
  return { binding, state, ...entry }
}

export function attachTeamSession(
  owner: AgentSession, admit: (configuration: unknown) => SessionTransport,
): void {
  const binding = requireRustRuntime() as unknown as RuntimeBinding
  const entry = admitInvocation(owner.definition, owner.options, {}, binding, {
    open: openInput(owner, false, false, false, { owner: states.has(owner), running: owner.isRunning, supported: true }),
    existing: false, closed: closed.has(owner), foreign: false, sealed: undefined,
    active: false, observer: false, runtime: false, overlay: false,
  })
  if (!entry) throw hostError(sessionDiagnostics().team)
  const state = begin(owner, admit, entry.grant.open!)
  state.team = true
}

export function exposeTeamSessionOptions(owner: AgentSession, team: AgentSessionTeamPort, name: string, instructions: string): void {
  const state = states.get(owner)
  const grant = state && teamGrants.get(state)
  if (!grant || !state) throw hostError(sessionDiagnostics().managed)
  const original = owner.options
  state.managedConfiguration = original
  // Rebind the two host capabilities without invoking any option accessor.
  const descriptors = Object.getOwnPropertyDescriptors(original)
  Object.defineProperty(owner, "options", {
    value: Object.freeze(Object.defineProperties({}, {
      ...descriptors,
      tools: { value: owner.effectiveCatalog(), enumerable: true },
      team: { value: Object.freeze({ team, name, role: grant.role, tools: grant.tools, instructions }), enumerable: true },
    })),
  })
  installManagedOptions(owner, state.managedConfiguration)
}

function observeTeamInvocation(owner: AgentSession, signal: AbortSignal): void {
  const name = sessionProfile(owner).notification
  try { if (name !== null) sessionInputs(owner.options).team?.team.observeInvocation?.(name, signal) } catch { /* Optional notification. */ }
}

export function experimentalSessionCompact(
  owner: AgentSession, invocation: AgentInvocationOptions = {},
): Promise<CompactionResult | null> {
  return compactOwnedRuntimeSession(owner, invocation).then(outcome => {
    if (outcome.failure !== undefined) throw outcome.failure
    return outcome.result
  })
}

export function compactOwnedRuntimeSession(
  owner: AgentSession, invocation: AgentInvocationOptions, configuration?: RuntimeSessionConfiguration,
): Promise<RuntimeCompactionOutcome> {
  const entry = enter(owner, invocation, "compact")
  if (entry?.denial) return Promise.reject(entry.denial)
  if (!entry) return Promise.reject(sessionError(owner))
  const { state } = entry
  invocation = entry.invocation
  const controller = new AbortController()
  const scope = runAbortScope(controller, invocation.signal)
  const tools = state.tools.map(toolSchema)
  const done = Promise.resolve().then(async () => {
    if (entry.grant.run.discovery) {
      await discoverRunSkills(owner, scope.signal, state.pendingSkills)
      delete state.pendingSkills
    }
    return performRuntimeCompaction(
      owner, state.engine, invocation, compactionPolicy(owner), tools, { lifecycle: state.lifecycle, signal: scope.signal, ...(configuration === undefined ? {} : { configuration }) },
    )
  }).finally(() => {
    expireReleaseActive(state)
    scope.dispose()
  })
  state.active = { controller, done }
  return done
}

function trackDrive(
  owner: AgentSession, state: SessionState, invocation: AgentInvocationOptions,
  controller: AbortController, cancellation: ReturnType<typeof runAbortScope>, running: Promise<AgentResponse>,
) {
  const done = invocation.signal === undefined ? running : running.finally(cancellation.dispose)
  state.active = { controller, done }
  observeTeamInvocation(owner, cancellation.signal)
  return done
}

export function experimentalSessionRun(
  owner: AgentSession, input: AgentInput | undefined, invocation: AgentInvocationOptions,
): Promise<AgentResponse> {
  const entry = enter(owner, invocation, "run")
  if (entry?.denial) return Promise.reject(entry.denial)
  if (!entry) return Promise.reject(sessionError(owner))
  const { state, grant, invocation: options } = entry
  return performWire<Promise<AgentResponse>>(grant.run.launch!, {
    observe: () => consumeWithObserver(startStream(owner, input, entry), options.onEvent!, sessionProfile(owner).observerTimeout),
    direct() {
      const controller = new AbortController()
      const scope = runAbortScope(controller, options.signal)
      const running = Promise.resolve().then(() => drive(owner, state, input, options, scope.signal, runTraceId(), grant))
      return trackDrive(owner, state, options, controller, scope, running)
    },
  })
}

export function streamOwnedRuntimeSession(
  owner: AgentSession,
  input: AgentInput | undefined,
  invocation: AgentInvocationOptions,
  configuration: RuntimeSessionConfiguration | undefined,
  additionalInstructions?: string,
): RuntimeSessionRunHandle | undefined {
  // Composition can attach user-supplied stream functions to a host without
  // an AgentSession. Only those external hosts use the registered functions.
  if (owner.definition === undefined) return undefined
  return experimentalSessionStream(owner, input, invocation, additionalInstructions, configuration)
}

export function experimentalSessionStream(
  owner: AgentSession, input: AgentInput | undefined, invocation: AgentInvocationOptions = {},
  additionalInstructions?: string,
  configuration?: RuntimeSessionConfiguration,
): RuntimeSessionRunHandle {
  const entry = enter(owner, invocation, "stream", configuration, additionalInstructions)
  if (entry?.denial) throw entry.denial
  if (!entry) throw sessionError(owner)
  return startStream(owner, input, entry, additionalInstructions, configuration)
}

function startStream(
  owner: AgentSession, input: AgentInput | undefined, entry: Exclude<ReturnType<typeof enter>, undefined | { denial: Error }>,
  additionalInstructions?: string, configuration?: RuntimeSessionConfiguration,
): RuntimeSessionRunHandle {
  const { state, invocation } = entry
  const controller = new AbortController()
  const { maxEvents, maxBytes, opening, bindings } = sessionProfile(owner)
  // Program children and managed peers may publish independently of a
  // session receipt. Their consumers need an independent queue lease.
  const streamPlan = entry.grant
  const events: RunEventsHandle = streamPlan.independent
    ? new entry.binding.RunEventsHandle(maxEvents, maxBytes)
    : { attached: { maxEvents, maxBytes, drained: true }, take: () => "", close() {} }
  const sealing = configuration !== undefined ? new AbortController() : undefined
  const runtimeLifecycle = streamPlan.track
  const delivery = streamDelivery(events, controller, sealing, configuration?.prepareTools !== undefined, runtimeLifecycle)
  const lifecycleTracker = (configuration as { lifecycleTracker?: SessionLifecycleTracker } | undefined)?.lifecycleTracker
  const streamLease = streamPlan.run
  const { runId, traceId, reportTraceId, parentSpanId, firstModel } = bindings.streamIdentity === "fresh"
    ? memberIdentity()
    : { firstModel: undefined, runId: runTraceId(), traceId: sessionInputs(owner.options).traceId!, reportTraceId: runTraceId(), parentSpanId: runSpanId() }
  const cancellation = runAbortScope(controller, invocation.signal)
  if (runtimeLifecycle) {
    if (streamLease.tracker === "register") {
      const reference = new WeakRef(owner)
      lifecycleTracker!.add(owner, reference)
      state.tracking = { tracker: lifecycleTracker!, reference }
    }
    state.lifecycleRun = { runId, oneShot: configuration?.oneShot === true, publish: delivery.closingEvent }
  }
  const stream = {
    events, traceId, reportTraceId, parentSpanId, firstModel, notify: delivery.notify, sourceSnapshots: delivery.sourceSnapshots,
    additionalInstructions, configuration, sealing: sealing?.signal,
  }
  let exposedTraceId = reportTraceId
  let running: Promise<AgentResponse>
  if (state.openObserved && opening === "synchronous") {
    const { command, effects, publish } = prepareDrive(owner, state, input, invocation, cancellation.signal, runId, entry.grant, stream)
    const opened = state.openObserved!(command, effects, publish, events)
    exposedTraceId = opened.traceId
    running = Promise.resolve().then(() => finishDrive(owner, state, effects, cancellation.signal, streamLease.success, opened.run))
  } else {
    running = Promise.resolve().then(() => drive(owner, state, input, invocation, cancellation.signal, runId, entry.grant, stream))
  }
  const done = trackDrive(owner, state, invocation, controller, cancellation, running)
  return delivery.expose(runId, exposedTraceId, done)
}

type RunDelivery = Pick<ReturnType<typeof streamDelivery>, "notify" | "sourceSnapshots">
  & Pick<ReturnType<typeof memberIdentity>, "traceId" | "reportTraceId" | "parentSpanId"> & {
  firstModel: ReturnType<typeof memberIdentity>["firstModel"] | undefined
  events: RunEventsHandle
  additionalInstructions?: string | undefined;
  configuration?: RuntimeSessionConfiguration | undefined;
  sealing?: AbortSignal | undefined;
}

export function modelSurface(owner: AgentSession, callable: readonly ToolDefinition[], native = owner.definition.nativeTools) {
  const { surface, interactive } = sessionProfile(owner)
  const schemas: ToolSchema[] = []
  let staticSchemaCount = 0
  for (const section of surface.schemas) {
    switch (section) {
      case "callable": for (const tool of callable) schemas.push(toolSchema(tool)); break
      case "selfCheck": schemas.push(selfCheckSchema()); break
      case "clarification": schemas.push(clarificationSchema(interactive)); break
    }
    if (section === surface.runtimeAfter) staticSchemaCount = schemas.length
  }
  const groups = { schemas, native }
  const modelTools = surface.model.flatMap<ModelToolSchema>(key => groups[key])
  return { schemas, staticSchemaCount, modelTools }
}

function driveIdentity(source: RunBinding["identity"], supplied: RunDelivery["traceId"] | undefined, delivery?: RunDelivery) {
  switch (source) {
    case "delivery": return delivery!
    case "session": return { traceId: supplied!, reportTraceId: runTraceId(), parentSpanId: runSpanId(), firstModel: undefined }
    case "fresh": {
      const ids = turnIdentity()
      return { traceId: ids.runId, reportTraceId: ids.traceId, parentSpanId: ids.spanId, firstModel: ids.firstModel }
    }
  }
}

function prepareDrive(
  owner: AgentSession,
  state: SessionState,
  input: AgentInput | undefined,
  invocation: AgentInvocationOptions,
  signal: AbortSignal,
  runId: string,
  strict: Pick<SessionStart, "strictInput"> & { run: RunBinding }, delivery?: RunDelivery,
) {
  const { definition, options } = owner
  const { registry, team, traceId: supplied, maxModelRequestBytes, userInputTimeoutMs } = sessionInputs(options)
  const tools = state.tools
  const instructions = delivery?.additionalInstructions
  const profile = sessionProfile(owner)
  const { schemas, staticSchemaCount, modelTools } = modelSurface(owner, selectToolSlots(tools, state.toolSlots))
  const source = (state.managedConfiguration ?? options).tools
  const memory = ownedMemoryStore(delivery?.configuration)
  const context = profile.bindings
  const run = strict.run
  const sessionInstructions = context.instructions === "team" ? team?.instructions : instructions
  const system = !run.refresh ? state.system : ownedSessionSystem(owner, sessionInstructions)
  let forcedSystem = run.refresh && profile.refresh === "forced" ? agentPolicy<string>("turnContentSystem", { system, forced: true }) : state.forcedSystem
  const format = run.format === "invocation" ? invocation.outputFormat : definition.outputFormat
  const request = sessionRequest(definition, invocation, owner.callConfig(invocation), system, modelTools, format, signal)
  const identity = driveIdentity(run.identity, supplied, delivery)
  const { traceId, reportTraceId, parentSpanId, firstModel } = identity
  const modelContext = invocationContext(definition, owner)
  const compaction = compactionPolicy(owner)
  const observation = profile.observed ? options.observation : undefined
  const configuration = delivery?.configuration
  const prepareToolSources = configuration?.prepareTools
  const programs = programConfig(options.experimentalPrograms, definition.nativeTools, definition.toolChoice)
  let runtimeTools: readonly ToolDefinition[] = []
  const question = programs === undefined ? undefined : programQuestion(profile.interactive, ownedSessionBroker(owner), userInputTimeoutMs)
  let programTools = tools
  let catalog: ReturnType<typeof programCallbacks>
  const programSource = context.programSource === "static" ? undefined : source as ToolRegistry
  const memoryBinding = run.memory === "bind" ? {
    config: memory!.descriptor, agentId: definition.id, conversationId: owner.conversationId,
  } : undefined
  const slots: RunCapabilities = {
    trailingSchemas: context.trailingSchemas,
    managedControl: run.managed ? name => owner.effectiveCatalog()?.get(name) : undefined,
    takeDetachedAround: profile.around
      ? id => {
        if (state.engine.takeDetachedAround === undefined) throw hostError(sessionDiagnostics().continuation)
        return state.engine.takeDetachedAround(id)
      } : undefined,
    lifecycle: state.lifecycle,
    programHost: programs === undefined ? undefined : {
      question,
      binding: state.engine as EngineSession, generation: programGenerations(),
      source: name => catalog.source(name),
    },
    captureRequestCatalog: programs === undefined ? undefined : () => {
      programTools = (context.programSource === "live" ? registeredSessionTools(owner) : tools).concat(runtimeTools)
      catalog = programCallbacks(programSource, definition.tools, programTools, runtimeTools, staticSchemaCount)
      const chosen = programTools.map(toolSchema)
      const groups = { chosen, controls: schemas.slice(catalog.trailing), native: definition.nativeTools }
      const allSchemas = profile.surface.program.flatMap<ModelToolSchema>(key => groups[key])
      const names = { chosen, question: question === undefined ? [] : [question] }
      return {
        tools: [...programTools], schemas: chosen, allSchemas,
        mode: catalog.mode,
        ...programRequestWidths(
          maxModelRequestBytes, request, allSchemas,
          profile.surface.question.flatMap(key => names[key].map(tool => tool.name)), forcedSystem,
        ),
      }
    },
    memoryStore: memory?.store,
    discoverSkills: !run.discovery ? undefined : async () => {
      await discoverRunSkills(owner, signal, state.pendingSkills)
      delete state.pendingSkills
      request.system = ownedSessionSystem(owner, sessionInstructions)
      if (forcedSystem !== undefined) {
        forcedSystem = agentPolicy<string>("turnContentSystem", { system: request.system, forced: true })
      }
      return { forcedSystem, requestLimit: modelRequestLimit(maxModelRequestBytes, request, forcedSystem) }
    },
    prepareToolSources: prepareToolSources === undefined ? undefined : logger => {
      if (logger === undefined) throw hostError(sessionDiagnostics().logger)
      const snapshot = prepareToolSources.call(configuration, signal, logger, modelTools.map(tool => tool.name))
      runtimeTools = snapshot.tools
      const projected = runtimeTools.map(toolSchema)
      schemas.splice(staticSchemaCount, 0, ...projected)
      modelTools.splice(staticSchemaCount, 0, ...projected)
      request.tools = modelTools
      return { tools: runtimeTools, references: snapshot.references, requestLimit: modelRequestLimit(maxModelRequestBytes, request, forcedSystem) }
    },
    runId, traceId: reportTraceId, parentSpanId, conversationId: owner.conversationId,
    agentId: definition.id, forcedSystem,
  }
  slots.hooks = options.hooks
  slots.policies = options.interceptors
  workerTools(owner, slots)
  workerTiming(owner, slots)
  slots.publishEvents = run.publish
  slots.notifyProgramStream = delivery?.notify
  slots.validateOutput = invocation.validateOutput
  slots.userInput = ownedSessionBroker(owner)
  slots.observation = observation
  slots.logger = delivery?.configuration?.logger
  slots.sealing = delivery?.sealing
  slots.contextSections = owner.contextSections
  slots.contextScope = { agentId: definition.id, conversationId: owner.conversationId }
  slots.hasNativeTools = profile.hasNativeTools
  slots.maintain = profile.compaction === "disabled" ? undefined
    : (trigger, effects) => performCompaction(owner, state.engine, invocation, compaction as AgentCompactionConfig, signal, {
      tools: schemas, trigger, lifecycle: state.lifecycle, runId, notify: delivery?.notify, additionalInstructions: instructions, effects,
    })
  sessionTimers(owner, slots)
  messageOwners.set(request, state.engine)
  const effects = runEffects(registry, request, tools, modelContext, undefined, slots, firstModel)
  const route = run.model ? { provider: request.provider, model: request.model } : undefined
  const traceDetails = run.publish ? sessionTrace(definition, owner, request, forcedSystem, schemas) : undefined
  const command: SessionStart = {
    modelHost: effects.modelHost,
    input, runId, traceId, reportTraceId,
    lifecycle: state.lifecycle === undefined ? undefined : {
      background: state.lifecycle.drain(),
      worker: profile.worker ? { ...profile.worker, task: team?.lifecycleTask } : undefined,
      conversationId: owner.conversationId, instructions: profile.instructionId ?? undefined,
      overlay: instructions !== undefined,
    },
    stamp: effects.stamp(), spanId: run.publish ? runSpanId() : undefined, route, traceDetails,
    memoryBinding,
    sessionSources: sessionSources(slots, tools),
    programs,
    ...(strict.strictInput && { strictInput: strict.strictInput }),
    ...sessionFlags(definition, invocation, format),
    observation: observation === undefined ? undefined
      : observationStart(observation, options.observationResource, definition.id, owner.conversationId),
    requestLimit: modelRequestLimit(maxModelRequestBytes, request, forcedSystem),
    encodedHistory: run.probeHistory ? historyPacketMarker(registry, request.provider) : undefined,
  }
  return { command, effects, publish: (publication: Publication) => {
    if (memoryBinding !== undefined) state.bound = true
    if (publication.toolSourceSnapshots !== undefined) {
      delivery?.sourceSnapshots?.(deepFreeze(publication.toolSourceSnapshots))
    }
    if (publication.eventsReady) return delivery?.notify(publication.events, publication)
  } }
}

async function drive(...args: Parameters<typeof prepareDrive>): Promise<AgentResponse> {
  const [owner, state, , , signal, , , delivery] = args
  let prepared: ReturnType<typeof prepareDrive>
  try {
    prepared = prepareDrive(...args)
  } catch (error) {
    expireReleaseActive(state)
    throw error
  }
  const { command, effects, publish } = prepared
  return finishDrive(owner, state, effects, signal, args[6].run.success, () => state.drive(command, effects, publish, delivery?.events))
}

function attachHistory(owner: AgentSession, state: SessionState, existing?: History): History {
  const { retentionSource } = sessionProfile(owner)
  const policy = retentionSource === "attached" ? existing?.imageRetentionPolicy() : undefined
  let detachedHistory: History | undefined
  const model = () => {
    if (detachedHistory !== undefined) return detachedHistory
    const history = History.fromSnapshot(
      retainedCheckpoint(owner, state)?.history ?? JSON.parse(state.engine.snapshot()) as HistorySnapshot,
      owner.options.historyLimits,
      policy ?? owner.options.imageRetention,
    )
    if (state.retainedImages !== undefined) history.recordImageRetention(state.retainedImages)
    return detachedHistory = history
  }
  const detached = () => state.checkpoint === undefined ? undefined : model()
  return linkedHistory(state.engine, detached, model, existing, existing?.entries(), 0, policy)
}

export function experimentalSessionHistory(owner: AgentSession): History | undefined {
  const state = states.get(owner)
  if (state === undefined) {
    historyExposed.add(owner)
    return undefined
  }
  return state.history ??= attachHistory(owner, state)
}

export function experimentalInject(owner: AgentSession, input: AgentInput): number {
  let state = states.get(owner)
  if (!state) {
    const entry = enter(owner, {}, "inject")
    if (!entry || entry.denial) throw sessionError(owner)
    state = entry.state
  }
  requireRustRuntime().coreJsGlue("sessionOptions", [
    "inject", input, closed.has(owner), state.sealed, owner.currentHistory.entries !== canonicalHistoryEntries,
  ])
  return state.engine.inject(JSON.stringify({ id: runTraceId(), input }))
}

export function experimentalUnansweredInput(owner: AgentSession): boolean | undefined {
  const state = states.get(owner)
  return state?.detachedUnanswered ?? state?.engine.hasUnansweredInput()
}

export function experimentalSessionMemory(owner: AgentSession): AgentMemory | undefined {
  const state = states.get(owner)
  if (state === undefined) {
    memoryExposed.add(owner)
    return undefined
  }
  return state.memory ??= linkedMemory(state.engine, () => detachedMemory(owner, state))
}
