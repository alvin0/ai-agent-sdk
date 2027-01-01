import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { AgentSessionOptions, AgentResumeSessionOptions, AgentSessionSnapshot,
  AgentSessionTeamPort } from "../../agent/define/session-contract.ts"
import { validateSessionSnapshot } from "../../agent/define/session/validation.ts"
import { captureResumedSkillActivations } from "./agent-session-skills.ts"
import { callerJournal } from "./run-history-handle.ts"
import { callerMemory } from "./run-engine-memory.ts"
import { captureWorkerSession } from "./session-catalog.ts"
import { hostError, installProfile, replaceProfile, sessionBinding, sessionDiagnostics } from "./session-bindings.ts"
import type { SessionState, SessionTransport } from "./run-leases.ts"
import { bindEngine, type EngineBinding } from "./session-transport.ts"
import { renderSession } from "./agent-session-system-instructions.ts"
import { closed, states, flow } from "./run-engine-session.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { admitInvocation, dynamicTeam } from "./run-engine.ts"
import { opening } from "./session-admission.ts"

type TeamGrant = { admit: boolean; role: string; tools: unknown }
type Attachment = {
  history: "shared" | "mirror" | "defer"
  memory: "share" | "mirror" | "defer"
  historySource: string
  memorySource: string
}
export type Open = Parameters<typeof installProfile>[1] & {
  team?: TeamGrant
  attachment: Attachment
  projectTeam?: boolean
}
type Capture = ReturnType<typeof captureWorkerSession>
type Admit = (configuration: unknown) => SessionTransport
const teamGrants = new WeakMap<SessionState, TeamGrant>()

function attachHistory(owner: AgentSession, state: SessionState, kind: Attachment["history"],
  history: AgentSession["currentHistory"]) {
  switch (kind) {
    case "shared": Object.assign(state, { history, linkedHistory: true }); break
    case "mirror":
      state.history = callerJournal(history) ? history : flow("mirrorHistory", owner, state, history)
  }
}

function attachMemory(owner: AgentSession, state: SessionState, kind: Attachment["memory"],
  memory?: AgentSession["memory"]) {
  if (kind === "share") Object.assign(state, { memory, linkedMemory: true, sharedMemory: true })
  if (kind !== "mirror") return
  if (callerMemory(memory)) Object.assign(state, { memory, sharedMemory: true })
  else state.memory = flow("mirrorMemory", owner, state, memory)
}

function install(owner: AgentSession, opened: Open, transport: SessionTransport, captured: Capture): SessionState {
  const { profile, team } = opened
  const spec = transport.instructions === undefined ? profile.system : profile.supplied
  const system = spec.external ? spec.placeholder
    : renderSession(owner, profile, transport.instructions, spec.source)
  const state: SessionState = {
    engine: transport.engine, drive: transport.drive,
    ...transport.openObserved ? { openObserved: transport.openObserved } : {},
    system, tools: captured.tools, toolSlots: transport.toolSlots,
    lifecycle: captured.lifecycle, hasSkills: profile.skills,
    ...spec.external ? { externalTeamInstructions: true } : {},
  }
  if (team) teamGrants.set(state, team)
  if (spec.forced) state.forcedSystem = flow("forced", system)
  states.set(owner, state)
  return state
}

function initialMemory(exposed: AgentSession["memory"] | undefined, attachment: Attachment,
  resumed?: AgentSessionSnapshot) {
  if (exposed && callerMemory(exposed)) return
  return attachment.memorySource === "owner" ? exposed!.snapshot() : resumed?.memory
}

export function beginSession(owner: AgentSession, opened: Open, binding: EngineBinding | Admit,
  resumed?: AgentSessionSnapshot) {
  installProfile(owner, opened)
  const { team, attachment } = opened
  if (team && !team.admit) throw hostError(sessionDiagnostics().team)
  const exposed = attachment.memory === "defer" ? undefined : owner.memory
  const history = owner.currentHistory
  const saved = attachment.historySource === "owner" ? history.snapshot() : resumed?.history
  const memory = initialMemory(exposed, attachment, resumed)
  const captured = captureWorkerSession(owner, {
    resumed: resumed === undefined ? undefined : true, history: saved, memory,
  }, opened.projectTeam)
  const transport = typeof binding === "function" ? (binding as Admit)(captured.configuration)
    : bindEngine(binding, captured.configuration)
  const state = install(owner, opened, transport, captured)
  attachHistory(owner, state, attachment.history, history)
  attachMemory(owner, state, attachment.memory, exposed)
  return state
}

export function attachTeamSession(owner: AgentSession, admit: Admit) {
  const { definition, options } = owner
  const team = { owner: states.has(owner), running: owner.isRunning, supported: true }
  const facts = {
    open: opening(owner, false, false, false, team), existing: false, closed: closed.has(owner), foreign: false,
    active: false, observer: false, runtime: false, overlay: false,
  }
  const entry = admitInvocation(definition, options, {}, requireRustRuntime(), facts)
  if (!entry) throw hostError(sessionDiagnostics().team)
  const state = beginSession(owner, entry.grant.open!, admit)
  Object.assign(state, { team: true, admit })
}

export function exposeTeamSessionOptions(owner: AgentSession, team: AgentSessionTeamPort, name: string,
  instructions: string) {
  const state = states.get(owner)!
  const grant = teamGrants.get(state)
  if (!grant || !state) throw hostError(sessionDiagnostics().managed)
  const original = owner.options
  state.managedConfiguration = original
  const descriptors: PropertyDescriptorMap = Object.getOwnPropertyDescriptors(original)
  descriptors.tools = { value: owner.effectiveCatalog(), enumerable: true }
  const { eager } = team as AgentSessionTeamPort & { eager?: unknown }
  const visible = Object.freeze({ team, name, role: grant.role, tools: grant.tools, instructions })
  descriptors.team = { value: visible, enumerable: true }
  const options = Object.freeze(Object.defineProperties({}, descriptors))
  Object.defineProperty(owner, "options", { value: options })
  replaceProfile(owner, state.managedConfiguration, eager)
}

function sessionFields(options: AgentResumeSessionOptions) {
  const configured: Record<PropertyKey, unknown> = Object.create(null)
  for (const key of Reflect.ownKeys(options)) {
    if (key === "snapshot" || key === "history" || key === "memory") continue
    if (Object.getOwnPropertyDescriptor(options, key)?.enumerable) configured[key] = Reflect.get(options, key)
  }
  return configured
}

export function restoreSession(definition: AgentDefinition, options: AgentResumeSessionOptions,
  create: (options: AgentSessionOptions) => AgentSession,
  validate: typeof validateSessionSnapshot = validateSessionSnapshot) {
  const { snapshot } = options
  const configured = sessionFields(options)
  validate(snapshot, definition.id, definition.skillOptions.maxSkills)
  const owner = create({ ...configured, conversationId: snapshot.conversationId } as AgentSessionOptions)
  const { skills } = snapshot
  const pending = skills != null && skills.activated.length
    ? captureResumedSkillActivations(snapshot.skills, owner.skills) : undefined
  const { AgentSessionEngine } = requireRustRuntime() as unknown as {
    AgentSessionEngine: EngineBinding["engine"]
  }
  const facts = { ...opening(owner, false, false, true), dynamic: dynamicTeam(owner.options) }
  const open = sessionBinding<Open>({ open: facts })
  const state = beginSession(owner, open, { engine: AgentSessionEngine }, snapshot)
  if (pending !== undefined) state.pendingSkills = pending
  return owner
}

export function restoreExperimentalSession(definition: AgentDefinition, options: AgentResumeSessionOptions,
  create: (options: AgentSessionOptions) => AgentSession) {
  if (admitInvocation(definition, options, {}, requireRustRuntime())) return restoreSession(definition, options, create)
  return undefined
}
