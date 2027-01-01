import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionOptions } from "../../agent/define/session-contract.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

// Only serializable snapshots enter these calls. The profile is private to
// the session and is replaced when the team installs its own options.
export function sessionBinding<T>(snapshot: object | "errors"): T {
  return JSON.parse(requireRustRuntime().sessionHost(JSON.stringify(snapshot))) as T
}

type Diagnostics = Record<"lead" | "team" | "managed" | "compact" | "reset" | "close" | "continuation" | "logger"
  | "catalog" | "toolSlot" | "ownership", Diagnostic>
let diagnostics: Diagnostics | undefined

export function sessionDiagnostics(): Diagnostics {
  return diagnostics ??= JSON.parse(requireRustRuntime().sessionHost('"errors"')) as Diagnostics
}

export type Diagnostic = { kind: keyof typeof classes; message: string; code?: string }
const classes = {
  Error: (d: Diagnostic, options?: ErrorOptions) => new Error(d.message, options),
  TypeError: (d: Diagnostic, options?: ErrorOptions) => new TypeError(d.message, options),
  RangeError: (d: Diagnostic, options?: ErrorOptions) => new RangeError(d.message, options),
  AgentSdkError: (d: Diagnostic, options?: ErrorOptions) => new AgentSdkError(d.message, d.code!, options),
}
export function hostError(d: Diagnostic, options?: ErrorOptions): Error {
  return classes[d.kind](d, options)
}

export function captureFailure(serialized: boolean, original?: unknown, options?: ErrorOptions): never {
  const packet = requireRustRuntime().sessionHost(JSON.stringify({ historyFailure: { serialized } }))
  const diagnostic = JSON.parse(packet) as Diagnostic | null
  throw diagnostic ? hostError(diagnostic, options) : original
}

export function valueTag(value: unknown): string {
  return value === null ? "null" : typeof value
}

// Reference values and symbols stay opaque. Never coerce a user object or invoke its toJSON.
export function captureLimit(value: unknown): readonly unknown[] {
  const tag = valueTag(value)
  switch (typeof value) {
    case "bigint": return [tag, String(value)]
    case "number": return [tag, Number.isFinite(value) ? value : String(value)]
    case "boolean": case "string": return [tag, value]
    default: return [tag]
  }
}

// Only the success disposition escapes the Rust admission and drive path.
export interface RunBinding {
  model: boolean
  identity: string
  probeHistory: boolean
  publish: boolean
  format: string
  refresh: boolean
  projectTeam?: boolean
  managed: boolean
  memory: string
  discovery: boolean
  launch: { key: string }
  tracker: string
  success: {
    lease: "close" | "keep" | "unconfigured"
    caller: boolean
    aborted: "report"
    pending: "propagate"
    published: "report"
  }
}

interface SystemSpec { external: boolean; source: string; forced: boolean; placeholder: string }
export interface Profile {
  mode: string
  interactive: boolean
  instructionId?: string
  worker?: { agentId: string; agentType: string }
  observed: boolean
  hasNativeTools: boolean
  refresh: string
  maxEvents: number
  maxBytes: number
  observerTimeout: number
  opening: string
  notification: string | null
  catalog: string
  system: SystemSpec
  supplied: SystemSpec
  broker: boolean
  skills: boolean
  skillControls?: boolean
  compaction: "definition" | "session" | "disabled"
  busy: Diagnostic
  retained: boolean
  execution: {
    maxTurns?: number
    maxToolCalls?: number
    maxTotalTokens?: number
    maxToolDuration?: number
    maxTurnDurationMs?: number
    maxParallel: number
    modelTimeout?: number
    useToolScheduler: boolean
    spillToolOutput: boolean
    finalizeSteps?: number
  }
  surface: import("./session-projection.ts").Surface
  bindings: { instructions: string; programSource: string; trailingSchemas: number; streamIdentity: string }
}

const managedOptions = new WeakMap<AgentSessionOptions, AgentSessionOptions>()
const profiles = new WeakMap<AgentSession, { options: AgentSessionOptions; value: Profile }>()

type Definition = AgentSession["definition"]
export const constructingWorkers = new WeakMap<AgentSessionOptions, Definition>()
export const workerProfiles = new WeakMap<AgentSessionOptions, Profile>()

const replacements = new WeakMap<AgentSession, Partial<Profile>>()
/** The profile that Rust keeps for a session, if it is for the options that the session has now. */
function installedProfile(owner: AgentSession) {
  const kept = profiles.get(owner)
  return kept?.options === owner.options ? kept?.value : undefined
}

/** When a getter returns a different object on each call, read each limit at its own capture point. */
function profileLimits(options: AgentSessionOptions) {
  return {
    parallel: options.runtimeLimits?.maxParallelToolCalls, finalize: options.runtimeLimits?.finalizeSteps,
    total: options.runtimeLimits?.maxTotalTokens, turn: options.runtimeLimits?.maxTurnDurationMs,
    tool: options.runtimeLimits?.maxToolDurationMs, model: options.runtimeLimits?.modelTimeoutMs,
    spill: !!options.spillStore, overflow: options.runtimeLimits?.toolResultOverflow,
  }
}

function catalogFacts(definition: Definition, options: AgentSessionOptions,
  tools: AgentSessionOptions["tools"], team: AgentSessionOptions["team"]) {
  return {
    broker: options.userInput !== undefined, skills: definition.skills.length, addedSkills: options.skills?.length,
    team: team !== undefined, name: team?.name, role: team?.role, agentType: team?.agentType,
    additional: tools !== undefined, array: Array.isArray(tools),
    turns: definition.maxTurns, calls: definition.maxToolCalls,
  }
}

export function profileFacts(definition: Definition, options: AgentSessionOptions) {
  const original = managedOptions.get(options)
  const { tools, team, eventBufferLimits, observation, compaction, experimentalCodeMode } = options
  const code = !!definition.experimentalCodeMode
  const registryArray = Array.isArray(original ? original.tools : tools)
  return {
    registryArray, trace: options.trace?.traceId != null, mode: definition.mode, managed: original !== undefined,
    ...catalogFacts(definition, options, tools, team),
    code, disableCode: experimentalCodeMode === false, sessionCode: !!experimentalCodeMode,
    limits: profileLimits(options), defaultDisabled: definition.compaction === false,
    overridePolicy: compaction !== undefined, disabled: compaction === false, observation: observation !== undefined,
    noop: observation === NOOP_OBSERVATION_PORT, retained: options.imageRetention !== undefined,
    native: definition.nativeTools.length, agent: definition.id, instructions: definition.instructions.length,
    maxEvents: eventBufferLimits?.maxEvents, maxBytes: eventBufferLimits?.maxBytes,
    observerTimeout: options.runtimeLimits?.observerTimeoutMs,
  }
}

export function sessionProfile(owner: AgentSession): Profile {
  const installed = installedProfile(owner)
  if (installed) return installed
  const { options } = owner
  const value = workerProfiles.get(options) ?? sessionBinding<Profile>({
    profile: profileFacts(owner.definition, owner.options),
  })
  profiles.set(owner, { options, value })
  return value
}

export function installProfile(owner: AgentSession, opened: { profile: Profile; managed?: Partial<Profile> }) {
  profiles.set(owner, { options: owner.options, value: opened.profile })
  if (opened.managed) replacements.set(owner, opened.managed)
}

export function replaceProfile(owner: AgentSession, original: AgentSessionOptions, eager: unknown) {
  managedOptions.set(owner.options, original)
  const { value } = profiles.get(owner)!
  const options = owner.options
  const replacement = replacements.get(owner)!
  const tail = replacement.bindings!.trailingSchemas
  if (typeof tail === "object") Object.assign(tail, { eager })
  profiles.set(owner, { options, value: { ...value, ...replacement } })
  replacements.delete(owner)
}
