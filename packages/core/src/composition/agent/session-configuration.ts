import type { AgentSessionOptions, AgentTeamMemberOptions } from "../../agent/define/session-contract.ts"
import { configureRuntimeSessionModel, type AgentSession } from "../../agent/define/session.ts"
import { managedLifecycleOptions } from "../../agent/hooks/session.ts"
import { codeModeSourceIds } from "../../agent/tool/program-grant.ts"
import type { RuntimeSessionConfiguration } from "../../internal/rust-host/agent-session-runtime-binding.ts"
import { sessionBinding } from "../../internal/rust-host/session-bindings.ts"
import { assertAgentIdentitySnapshot } from "../identity/agent.ts"
import { assertCapabilityIdentityNamespace } from "../identity/error.ts"
import { validateMemoryResumeBinding } from "../memory/resume.ts"
import { createRuntimeMemoryPersistence } from "../memory/run.ts"
import type { CapturedMemoryBinding } from "../memory/types.ts"
import { snapshotToolSources } from "../tool-source/snapshot.ts"
import type { CapturedToolSource } from "../tool-source/types.ts"
import type { BoundRuntimeAgentDefinition } from "./definition.ts"
import { captureRuntimeSessionOptions } from "./options.ts"
import type { RuntimeAgentHost } from "./session-host.ts"
import type { RuntimeAgentSessionOptions, RuntimeAgentSessionSnapshot } from "./types.ts"

type WorkOverride = "steps" | "toolCalls"

interface Configuration {
  memory: "definition" | "session" | "disabled"
  resume: boolean
  identity: boolean
  sources: boolean
  lifecycle: boolean
  overrides: readonly WorkOverride[]
}

interface Setup {
  host: RuntimeAgentHost
  definition: BoundRuntimeAgentDefinition
  context: RuntimeSessionContext
  options: RuntimeAgentSessionOptions
  limits?: RuntimeAgentSessionOptions["runtimeLimits"]
  plan: Configuration
}

function resources({ legacy }: BoundRuntimeAgentDefinition, { memory, tools, skills }: RuntimeAgentSessionOptions) {
  return {
    memory: memory == null ? undefined : memory !== false,
    tools: legacy.tools.length > 0 || legacy.nativeTools.length > 0, extraTools: !!tools?.length,
    skills: legacy.skills.length, extraSkills: skills?.length, allowed: legacy.skillIds?.length,
  }
}

function configuration(definition: BoundRuntimeAgentDefinition, options: RuntimeAgentSessionOptions,
  context: RuntimeSessionContext) {
  return sessionBinding<Configuration>({ configure: {
    ...resources(definition, options),
    runtime: {
      prepared: context.preparedTeamOptions !== undefined, resume: context.snapshot !== undefined,
      sources: definition.toolSources.length, additionalSources: options.toolSources?.length,
      lifecycle: definition.lifecycleHooks !== undefined, localLifecycle: options.lifecycleHooks !== undefined,
    },
  } })
}

function prepare(host: RuntimeAgentHost, definition: BoundRuntimeAgentDefinition,
  input: RuntimeAgentSessionOptions, context: RuntimeSessionContext): Setup {
  host.operations.assertActive()
  const options = context.preparedTeamOptions ?? captureRuntimeSessionOptions(input)
  const plan = configuration(definition, options, context)
  return { host, definition, options, context, plan }
}

export function assertSessionIdentity({ legacy }: BoundRuntimeAgentDefinition, options: RuntimeAgentSessionOptions,
  additionalToolNames?: readonly string[]) {
  assertAgentIdentitySnapshot({
    tools: [...legacy.tools, ...options.tools ?? []], nativeTools: legacy.nativeTools,
    skills: [...legacy.skills, ...options.skills ?? []],
    ...legacy.skillIds === undefined ? {} : { allowedSkillIds: legacy.skillIds },
    ...additionalToolNames === undefined ? {} : { additionalToolNames },
  })
}

function selectMemory({ plan, options, definition, context }: Setup) {
  let binding: CapturedMemoryBinding | undefined
  if (plan.memory === "definition") binding = definition.memory
  if (plan.memory === "session") binding = options.memory as CapturedMemoryBinding
  if (plan.resume) validateMemoryResumeBinding(context.snapshot!, binding)
  return binding
}

function sourcesFor({ plan, definition, options }: Setup) {
  if (!plan.sources) return { sources: undefined, ids: [] }
  const sources = [...definition.toolSources, ...options.toolSources ?? []]
  const ids = sources.map(source => source.id)
  assertCapabilityIdentityNamespace("TOOL_SOURCE_ID_CONFLICT", "tool-source-id", ids)
  return { sources: Object.freeze(sources), ids }
}

// Destructuring reads the two work limits first, then the enumerable settings.
// The checked agent override reads each non-empty field again to obtain its value.
function selectAgent(setup: Setup) {
  const { plan, options, definition } = setup
  const limits = options.runtimeLimits
  if (limits == null) return definition.legacy
  const { maxSteps: _steps, maxToolCalls: _calls, ...shared } = limits
  if (Object.keys(shared).length) setup.limits = shared
  const read = (kind: WorkOverride) => kind === "steps" ? limits.maxSteps : limits.maxToolCalls
  if (!plan.overrides.some(kind => read(kind) !== undefined)) return definition.legacy
  const overrides = {}
  for (const kind of plan.overrides) {
    if (read(kind) === undefined) continue
    Object.assign(overrides, kind === "steps" ? { maxTurns: read(kind) } : { maxToolCalls: read(kind) })
  }
  return definition.legacy.with(overrides)
}

function sharedOptions({ definition, options, host, context, plan, limits }: Setup, ids: readonly string[]) {
  const { tools, skills, skillCwd, userInput, approvals, experimentalCodeMode, experimentalPrograms, interceptors,
    contextSections, hooks, usagePolicy, historyLimits, imageRetention, toolErrorRendering, spillStore,
    strictSkillCandidates, onSkillDiagnostic, ledgerLimits, eventBufferLimits, compaction } = options
  const lifecycle = plan.lifecycle ? managedLifecycleOptions(definition.lifecycleHooks, options.lifecycleHooks) : {}
  const fields = { tools, skills, skillCwd, userInput, approvals, experimentalCodeMode, experimentalPrograms,
    interceptors, contextSections, hooks, usagePolicy, historyLimits, imageRetention, toolErrorRendering, spillStore,
    strictSkillCandidates, onSkillDiagnostic, ...lifecycle, ledgerLimits, eventBufferLimits, compaction,
    team: context.team, runtimeLimits: limits }
  const defined = Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== undefined))
  return { registry: host.registry, observation: host.observation, observationResource: host.resource,
    [codeModeSourceIds]: ids, ...defined } as AgentSessionOptions
}

function create(setup: Setup, ids: readonly string[]) {
  const agent = selectAgent(setup)
  const shared = sharedOptions(setup, ids)
  if (setup.plan.resume) return agent.resumeSession({ ...shared, snapshot: setup.context.snapshot! })
  const { conversationId } = setup.options
  return agent.createSession(conversationId === undefined ? shared : { ...shared, conversationId })
}

function bind(setup: Setup, session: AgentSession, sources: readonly CapturedToolSource[] | undefined,
  memory: CapturedMemoryBinding | undefined) {
  const { host, definition, context, options } = setup
  const { model, effort, maxTokens } = definition
  const binding: RuntimeSessionConfiguration = {
    provider: model.provider, model: model.id, oneShot: context.oneShot === true,
    ...effort === undefined ? {} : { reasoningEffort: effort },
    ...maxTokens === undefined ? {} : { maxTokens },
    logger: correlation => host.observation.correlatedLogger(correlation, { scope: "sdk.agent.run" }),
  }
  if (session.lifecycle.registry !== undefined) {
    session.lifecycle.trackIn(host.sessionLifecycles)
    Object.assign(binding, { lifecycleTracker: host.sessionLifecycles })
  }
  if (options.spillStore !== undefined) Object.assign(binding, { spillStore: options.spillStore })
  if (sources) Object.assign(binding, { prepareTools: snapshotToolSources.bind(undefined, sources) })
  if (memory) {
    const timeoutMs = setup.limits?.memoryOperationTimeoutMs
    Object.assign(binding, { memory: createRuntimeMemoryPersistence(memory, definition.legacy.id, timeoutMs),
      ownedMemoryStore: { binding: memory, timeoutMs } })
  }
  configureRuntimeSessionModel(session, binding)
}

export function createConfiguredSession(host: RuntimeAgentHost, definition: BoundRuntimeAgentDefinition,
  rawOptions: RuntimeAgentSessionOptions, context: RuntimeSessionContext) {
  const setup = prepare(host, definition, rawOptions, context)
  if (setup.plan.identity) assertSessionIdentity(definition, setup.options)
  const memory = selectMemory(setup)
  const { sources, ids } = sourcesFor(setup)
  const session = create(setup, ids)
  bind(setup, session, sources, memory)
  return { session, observerTimeoutMs: setup.options.runtimeLimits?.observerTimeoutMs }
}
export interface RuntimeSessionContext {
  readonly oneShot?: boolean
  readonly snapshot?: RuntimeAgentSessionSnapshot
  readonly team?: AgentTeamMemberOptions
  readonly ownerSignal?: AbortSignal
  readonly preparedTeamOptions?: RuntimeAgentSessionOptions
}
