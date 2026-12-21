import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionOptions } from "../../agent/session-contract.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

// Only serializable snapshots enter these calls. The profile is private to
// the session and is replaced when the team installs its own options.
export function sessionBinding<T>(snapshot: object | "errors"): T {
  return JSON.parse(requireRustRuntime().sessionHost(JSON.stringify(snapshot))) as T
}

type Diagnostics = Record<"stopped" | "hookReplacement" | "modelReceipt", string> & Record<"lead" | "team" | "managed" | "compact" | "reset" | "closing" | "continuation" | "logger" | "catalog" | "toolSlot" | "missingReplay" | "width" | "slot" | "number", Diagnostic>
let diagnostics: Diagnostics | undefined

export function sessionDiagnostics(): Diagnostics {
  return diagnostics ??= JSON.parse(requireRustRuntime().sessionHost('"errors"')) as Diagnostics
}

export function summaryTimer(ms: number): { duration: number; message: string } {
  return JSON.parse(requireRustRuntime().sessionHost(JSON.stringify({ summaryTimer: { ms } })))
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

export type ReleaseReceipt = import("./host-executor.ts").WireAction
export interface RunBinding {
  publish: boolean
  probeHistory: boolean
  identity: "delivery" | "session" | "fresh"
  managed: boolean
  launch?: import("./host-executor.ts").WireAction<"direct" | "observe">
  refresh: boolean
  format: "invocation" | "definition"
  model: boolean
  memory: "bind" | "reuse" | "none"
  tracker: "register" | "reuse"
  success: {
    lease: "close" | "keep" | "unconfigured"
    caller: boolean
    aborted: "report"
    pending: "propagate"
    published: "report"
  }
  discovery: boolean
}

export interface Profile {
  execution: {
    maxTurns?: number; maxToolCalls?: number; maxTotalTokens?: number; maxTurnDurationMs?: number
    maxParallel: number; finalizeSteps?: number; maxToolDuration?: number; spillToolOutput: boolean
    useToolScheduler: boolean; dropPrunedImages: boolean; modelTimeout?: number
  }
  skillControls?: boolean
  surface: {
    schemas: ("callable" | "selfCheck" | "clarification")[]
    runtimeAfter: "callable"
    trailing: number
    model: ("schemas" | "native")[]
    program: ("chosen" | "controls" | "native")[]
    question: ("chosen" | "question")[]
  }
  retentionSource: "attached" | "options"
  mode: string
  broker: boolean
  interactive: boolean
  selfCheck: boolean
  skills: boolean
  catalog: "definition" | "extended" | "effective"
  compaction: "definition" | "disabled" | "session"
  refresh: "forced" | "render"
  system: { placeholder: string; source: "owner" | "managed"; external: boolean; forced: boolean }
  supplied: Profile["system"]
  restrictedSource: "definition"
  opening: "synchronous" | "defer"
  bindings: {
    instructions: "team" | "invocation"
    programSource: "static" | "live" | "managed"
    streamIdentity: "provided" | "fresh"
    trailingSchemas: number
  }
  observed: boolean
  around: boolean
  retained: boolean
  hasNativeTools: boolean
  worker: { agentId: string; agentType: string } | null
  instructionId: string | null
  notification: string | null
  busy: Diagnostic
  maxEvents: number
  maxBytes: number
  observerTimeout: number
}

export interface TeamGrant { admit: boolean; role: "lead"; tools: "full" }
export interface OpenReceipt {
  managed?: Partial<Profile>
  profile: Profile
  team: TeamGrant | null
  attachment: {
    history: "shared" | "mirror" | "defer"; memory: "share" | "mirror" | "defer"
    historySource: "restored" | "owner" | "empty"; memorySource: "restored" | "owner" | "empty"
  }
}

const managedOptions = new WeakMap<AgentSessionOptions, AgentSessionOptions>()
const profiles = new WeakMap<AgentSession, { options: AgentSessionOptions; value: Profile }>()

type Definition = AgentSession["definition"]
export const constructingWorkers = new WeakMap<AgentSessionOptions, Definition>()
export const workerProfiles = new WeakMap<AgentSessionOptions, Profile>()

export function captureProfile(definition: Definition, options: AgentSessionOptions) {
  const original = managedOptions.get(options)
  const { tools, team, eventBufferLimits, observation, compaction } = options
  const registry = original ? original.tools : tools
  return {
    registryArray: Array.isArray(registry), trace: options.trace?.traceId !== undefined,
    mode: definition.mode, managed: original !== undefined, broker: options.userInput !== undefined,
    skills: definition.skills.length, addedSkills: options.skills?.length,
    team: team !== undefined, name: team?.name, role: team?.role, agentType: team?.agentType,
    code: Boolean(definition.experimentalCodeMode), sessionCode: Boolean(options.experimentalCodeMode),
    additional: tools !== undefined, array: Array.isArray(tools),
    turns: definition.maxTurns, calls: definition.maxToolCalls,
    limits: {
      parallel: options.runtimeLimits?.maxParallelToolCalls, finalize: options.runtimeLimits?.finalizeSteps,
      total: options.runtimeLimits?.maxTotalTokens, turn: options.runtimeLimits?.maxTurnDurationMs,
      tool: options.runtimeLimits?.maxToolDurationMs, model: options.runtimeLimits?.modelTimeoutMs,
      spill: options.spillStore !== undefined, overflow: options.runtimeLimits?.toolResultOverflow,
      persist: options.imageRetention?.persist,
    },
    defaultDisabled: definition.compaction === false, overridePolicy: compaction !== undefined, disabled: compaction === false,
    observation: observation !== undefined, noop: observation === NOOP_OBSERVATION_PORT,
    around: options.interceptors?.map(policy => policy.around !== undefined),
    retained: options.imageRetention !== undefined, native: definition.nativeTools.length,
    agent: definition.id, instructions: definition.instructions.length,
    maxEvents: eventBufferLimits?.maxEvents, maxBytes: eventBufferLimits?.maxBytes,
    observerTimeout: options.runtimeLimits?.observerTimeoutMs,
  }
}

const replacements = new WeakMap<AgentSession, Partial<Profile>>()
export function opening(owner: AgentSession, attachment: object, team?: object) {
  return { profile: captureProfile(owner.definition, owner.options), attachment, team }
}

export function installSessionBindings(owner: AgentSession, receipt: OpenReceipt) {
  profiles.set(owner, { options: owner.options, value: receipt.profile })
  if (receipt.managed) replacements.set(owner, receipt.managed)
}

export function sessionProfile(owner: AgentSession) {
  const { options } = owner
  const installed = profiles.get(owner)
  if (installed?.options === options) return installed.value
  // Workers without a standalone engine and replaced options bind here.
  const value = workerProfiles.get(options) ?? sessionBinding<Profile>({ profile: captureProfile(owner.definition, owner.options) })
  profiles.set(owner, { options, value })
  return value
}

export function installManagedOptions(owner: AgentSession, original: AgentSessionOptions) {
  managedOptions.set(owner.options, original)
  const profile = profiles.get(owner)!.value
  profiles.set(owner, { options: owner.options, value: { ...profile, ...replacements.get(owner) } })
  replacements.delete(owner)
}
