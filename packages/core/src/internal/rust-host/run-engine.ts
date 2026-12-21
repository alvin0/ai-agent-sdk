import { captureProfile, constructingWorkers, workerProfiles, type Profile, type OpenReceipt, type RunBinding } from "./session-bindings.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { entrySnapshot } from "./entry-snapshot.ts"
import { resolveImageRetention, imagePlaceholderHandle } from "../../agent/history/image-retention.ts"
import { resolveToolErrorRendering } from "../../agent/tool/errors.ts"
import type { AgentInvocationOptions, AgentRuntimeLimits, AgentSessionOptions } from "../../agent/session-contract.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"

import { captureInterceptor } from "./tool-capture.ts"

const layout = {
  elementCapture: new Map([["interceptors", captureInterceptor]]),
  opaque: new Set(["registry", "history", "approvals", "spillStore", "signal", "userInput", "observation",
    "experimentalCodeMode", "snapshot", "memory", "experimentalPrograms", "observationResource"]),
  arrays: new Set(["tools"]),
  shallow: new Set(["team", "tools", "skills", "interceptors", "runtimeLimits", "contextSections", "compaction", "hooks"]),
  members: new Map([["estimator", ["id", "estimate"]]]),
  receivers: new Set(["estimator"]), descriptors: new Set<PropertyKey>(), symbols: [],
  brands: [(value: object) => value instanceof RegExp],
}
type EntryError = { name: "RangeError" | "TypeError"; message: string }
const errors = { RangeError, TypeError }
interface Admission { normalize: boolean; emptyLimits?: AgentRuntimeLimits; profile?: Profile; supported: boolean; image: boolean; rendering: boolean; error?: EntryError }
// Keep the captured JS identities with the options admission, including
// nested data used after a promise turn. Replacing options changes the key.
function sessionView(options: AgentSessionOptions, supported?: boolean) {
  const { registry, trace, lifecycleHooks, team, runtimeLimits } = options
  return { supported, registry, traceId: trace?.traceId, lifecycleHooks, team,
    maxModelRequestBytes: runtimeLimits?.maxModelRequestBytes, userInputTimeoutMs: runtimeLimits?.userInputTimeoutMs }
}
const admitted = new WeakMap<object, ReturnType<typeof sessionView>>()
export function sessionInputs(options: AgentSessionOptions) {
  const view = admitted.get(options)
  if (view) return view
  const replacement = sessionView(options)
  admitted.set(options, replacement)
  return replacement
}
function admit<T extends object>(input: T, purpose: string | ((value: T) => object)) {
  const { value, packet } = entrySnapshot(input, purpose, layout)
  const plan = JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as Admission
  if (plan.error) throw new errors[plan.error.name](plan.error.message)
  return { value, plan }
}

export function captureRuntimeLimits(runtimeLimits?: AgentRuntimeLimits): Readonly<AgentRuntimeLimits> {
  const { value, plan } = admit({ runtimeLimits }, "options")
  return plan.emptyLimits ? Object.freeze(plan.emptyLimits) : value.runtimeLimits!
}
export function captureSessionOptions(input: AgentSessionOptions): AgentSessionOptions {
  const worker = constructingWorkers.get(input)
  const { value, plan } = admit(input, worker ? options => ({ worker: captureProfile(worker, options) }) : "options")
  const options = plan.normalize ? Object.freeze({
    ...value, ...(plan.image && { imageRetention: resolveImageRetention(value.imageRetention)! }),
    ...(plan.rendering && { toolErrorRendering: resolveToolErrorRendering(value.toolErrorRendering)! }),
  }) : value
  admitted.set(options, sessionView(options, plan.supported))
  if (plan.profile) workerProfiles.set(options, plan.profile)
  return options
}

export function validRunGuards(input: AgentRuntimeLimits) {
  return requireRustRuntime().admitSessionEntry(entrySnapshot(input, "guards", layout).packet) === "true"
}

interface Grant {
  open?: OpenReceipt
  reusable?: Record<string, number | boolean> | null
  error?: EntryError
  busy?: "compact" | "busy"
  run: RunBinding
  history: boolean; memory: boolean; independent: boolean; track: boolean
  strictInput?: { image: boolean; document: boolean }
}
// A grant belongs to an idle session lease and one method. A different
// options object, busy lease or nonempty invocation always enters admission.
const permits = new WeakMap<object, { options: AgentSessionOptions; method: string; grant: Grant }>()
type SchemaBinding = { deepToolSchema?: unknown; userInputToolSchema?: unknown }

function capabilities(definition: AgentDefinition, options: AgentSessionOptions, runtime: SchemaBinding, dynamic: boolean) {
  const { mode, outputFormat } = definition
  const format = outputFormat?.type
  return { mode, format: typeof format === "string" ? format : undefined,
    ...memberCapabilities(options, runtime, dynamic) }
}

function memberCapabilities(options: AgentSessionOptions, runtime: SchemaBinding, dynamic: boolean) {
  const factory = options.imageRetention?.placeholder
  return {
    deep: typeof runtime.deepToolSchema === "function", input: typeof runtime.userInputToolSchema === "function",
    broker: options.userInput !== undefined, dynamic,
    placeholder: factory !== undefined, standard: factory !== undefined && factory === imagePlaceholderHandle(),
  }
}

// Managed open bundles both member snapshots into its existing receipt.
export function memberSessionSnapshot(input: AgentSessionOptions, runtime: object) {
  return JSON.parse(entrySnapshot(input, (options: AgentSessionOptions) => ({
    member: memberCapabilities(options, runtime as SchemaBinding, options.team?.team.filterCatalog !== undefined),
  }), layout).packet) as unknown
}

export function retainAdmission(session: object, options: AgentSessionOptions, method: string, grant: Grant) {
  if (grant.reusable && permits.get(session)?.grant !== grant) permits.set(session, { options, method, grant })
}

export function admitInvocation(definition: AgentDefinition, options: AgentSessionOptions,
  invocation: AgentInvocationOptions, runtime: SchemaBinding, lease?: {
    existing: boolean; closed: boolean; foreign: boolean; sealed: boolean | undefined
    active: boolean; observer: boolean; runtime: boolean; overlay: boolean; [key: string]: unknown
  }, session?: object, method?: string) {
  const dynamic = options.team?.team.filterCatalog !== undefined
  const keys = Reflect.ownKeys(invocation)
  const permit = session && permits.get(session)
  if (permit && permit.options === options && permit.method === method && lease) {
    const live: Record<string, unknown> = { ...lease, sealed: !!lease.sealed, keys: keys.length, dynamic }
    if (Object.entries(permit.grant.reusable!).every(([key, fact]) => live[key] === fact))
      return { grant: permit.grant, invocation: Object.freeze({}) as AgentInvocationOptions }
  }
  const { value, packet } = entrySnapshot(invocation, { invocation: {
    ...lease, programs: options.experimentalPrograms !== undefined,
    supported: admitted.get(options)?.supported ?? admit(options, "support").plan.supported,
    ...capabilities(definition, options, runtime, dynamic),
  } }, layout, keys)
  const grant = JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as Grant | null
  if (grant?.error) throw new errors[grant.error.name](grant.error.message)
  return grant ? { grant, invocation: value } : undefined
}
