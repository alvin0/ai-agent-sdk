import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionOptions } from "../../agent/session-contract.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { sessionFlow } from "./session-flow.ts"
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

// Only the success disposition escapes the Rust admission and drive path.
export interface RunBinding {
  success: {
    lease: "close" | "keep" | "unconfigured"
    caller: boolean
    aborted: "report"
    pending: "propagate"
    published: "report"
  }
}

interface Profile {
  execution: { maxTurns?: number }
  surface: {
    trailing: number
    question: ("chosen" | "question")[]
  }
  bindings: { trailingSchemas: number }
}

const managedOptions = new WeakMap<AgentSessionOptions, AgentSessionOptions>()
const profiles = new WeakMap<AgentSession, { options: AgentSessionOptions; value: Profile }>()

type Definition = AgentSession["definition"]
export const constructingWorkers = new WeakMap<AgentSessionOptions, Definition>()
export const workerProfiles = new WeakMap<AgentSessionOptions, Profile>()

const replacements = new WeakMap<AgentSession, Partial<Profile>>()
export function profileStore() {
  return { replacements, profiles, managedOptions, workerProfiles, sessionBinding, noop: NOOP_OBSERVATION_PORT,
    aroundFlags: (options: AgentSessionOptions) => options.interceptors?.map(policy => policy.around !== undefined) }
}
export function captureProfile(definition: Definition, options: AgentSessionOptions): object {
  return sessionFlow(profileStore, "profileFacts", definition, options)
}
export function sessionProfile(owner: AgentSession): Profile {
  return sessionFlow(profileStore, "profile", owner)
}
