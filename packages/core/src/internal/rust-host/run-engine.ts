import { requireRustRuntime } from "../rust-runtime/index.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import { constructingWorkers, profileFacts, workerProfiles } from "./session-bindings.ts"
import { methodView, entrySnapshot, optionKeys } from "./entry-snapshot.ts"
import { admissionEvents } from "./run-option-keys.ts"
import { resolveImageRetention } from "../../agent/history/image-retention.ts"
import { resolveToolErrorRendering } from "../../agent/tool/errors.ts"
import type { AgentRuntimeLimits, AgentSessionOptions } from "../../agent/define/session-contract.ts"


// These fields are read by name, so an object of a class can give them through its prototype.
export const lifecycleFields = [...admissionEvents, "id", "matcher", "timeoutMs", "onFailure", "async", "handler"]
const inheritedFields = new Map([
  ["hooks", ["beforeStep", "onRequestError"]],
  ["lifecycleHooks", lifecycleFields],
  ["usagePolicy", ["onMissing", "estimateTimeoutMs", "estimator"]],
  ["imageRetention", ["keepLatest", "persist", "placeholder"]],
])
const scopedHooks = ["beforeStep", "onRequestError", "afterToolBatch"]
const inherited = {
  // Only a session with lifecycle hooks reads the tool batch hook by name.
  get: (name: string, options: AgentSessionOptions) =>
    name === "hooks" && options.lifecycleHooks ? scopedHooks : inheritedFields.get(name),
}
const invocationKeys = (input: object) => optionKeys(input, ["signal", "onEvent"])

const entryLayout = {
  elementCapture: new Map([["interceptors", methodView]]),
  opaque: new Set(["registry", "history", "approvals", "spillStore", "signal", "userInput", "observation",
    "experimentalCodeMode", "snapshot", "memory", "experimentalPrograms", "observationResource"]),
  arrays: new Set(["tools", "contextSections"]),
  shallow: new Set(["team", "tools", "skills", "interceptors", "runtimeLimits", "contextSections", "compaction",
    "hooks"]),
  members: new Map([["estimator", ["id", "estimate"]]]), inherited,
  receivers: new Set(["estimator", "hooks"]),
  // A handler runs as a method of the registration that the caller wrote.
  live: (value: object, names?: readonly string[]) => names === lifecycleFields && "handler" in value,
  descriptors: new Set<PropertyKey>(), symbols: [],
  brands: [(value: object) => value instanceof RegExp],
}
const admitted = new WeakMap<object, ReturnType<typeof sessionInputs>>()
export function capturedInputs(options: AgentSessionOptions) {
  return admitted.get(options) ?? sessionInputs(options)
}

interface OptionPlan<T> {
  supported: unknown
  error?: TeamFault
  emptyLimits?: AgentRuntimeLimits
  image: boolean
  rendering: boolean
  normalize: boolean
  profile?: Parameters<typeof workerProfiles.set>[1]
  construction: T
}

function admission<T>(packet: string): OptionPlan<T> {
  const result = JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as OptionPlan<T>
  if (result.error) throw teamError(result.error)
  return result
}

// Retain the original references also for reads that follow a promise turn. A replacement changes the key.
function sessionInputs(options: AgentSessionOptions, supported?: unknown) {
  const { registry, trace, lifecycleHooks, team, runtimeLimits } = options
  const view = {
    supported, registry, traceId: trace?.traceId ?? undefined, lifecycleHooks, team,
    maxModelRequestBytes: runtimeLimits?.maxModelRequestBytes, userInputTimeoutMs: runtimeLimits?.userInputTimeoutMs,
  }
  admitted.set(options, view)
  return view
}

export function captureRuntimeLimits(runtimeLimits?: AgentRuntimeLimits): Readonly<AgentRuntimeLimits> {
  const { packet, value } = entrySnapshot({ runtimeLimits }, "options", entryLayout)
  const { emptyLimits } = admission(packet)
  return emptyLimits ? Object.freeze(emptyLimits) : value.runtimeLimits!
}

function normalized(options: AgentSessionOptions, plan: OptionPlan<unknown>): AgentSessionOptions {
  if (!plan.normalize) return options
  const patch = {}
  if (plan.image) Object.assign(patch, { imageRetention: resolveImageRetention(options.imageRetention) })
  if (plan.rendering) {
    Object.assign(patch, { toolErrorRendering: resolveToolErrorRendering(options.toolErrorRendering) })
  }
  return Object.freeze({ ...options, ...patch })
}

// Cache one successful decision per definition. The key is the complete serialized
// fact packet. The option view, handles, memory, catalog and limits belong to the new owner.
const creation = new WeakMap<object, { packet: string; plan: OptionPlan<unknown> }>()

function construction<T>(source: object, packet: string) {
  const prior = creation.get(source)
  if (prior?.packet === packet) return prior.plan as OptionPlan<T>
  const plan = admission<T>(packet)
  creation.set(source, { packet, plan })
  return plan
}

export function captureSessionEntry<T>(input: AgentSessionOptions, source?: object,
  create?: (view: AgentSessionOptions) => object) {
  const definition = constructingWorkers.get(input)
  const snapshot = entrySnapshot(input, (view: AgentSessionOptions) => {
    const worker = definition && profileFacts(definition, view)
    if (create) return { create: { options: create(view), worker } }
    return worker ? { worker } : "options"
  }, entryLayout, undefined, source !== undefined && !definition)
  const { packet, value } = snapshot
  const plan = source && "reusable" in snapshot && snapshot.reusable
    ? construction<T>(source, packet) : admission<T>(packet)
  const options = normalized(value, plan)
  sessionInputs(options, plan.supported)
  if (plan.profile) workerProfiles.set(options, plan.profile)
  return { options, plan: plan.construction }
}

export function captureSessionOptions(input: AgentSessionOptions): AgentSessionOptions {
  return captureSessionEntry(input).options
}

type Runtime = ReturnType<typeof requireRustRuntime> & { deepToolSchema?: unknown; userInputToolSchema?: unknown }
type Definition = import("../../agent/define/session.ts").AgentSession["definition"]
type Invocation = import("../../agent/define/session-contract.ts").AgentInvocationOptions

export interface Grant {
  strictInput?: { image?: boolean; document?: boolean }
  independent: boolean
  track: boolean
  open?: import("./session-opening.ts").Open
  reusable?: boolean
  busy?: "busy" | "compact" | import("./session-bindings.ts").Diagnostic
  history: boolean
  memory: boolean
  run: import("./session-bindings.ts").RunBinding
}

export function dynamicTeam(options: AgentSessionOptions) {
  return options.team?.team.filterCatalog !== undefined
}

function capabilities(options: AgentSessionOptions, dynamic: boolean, runtime: Runtime) {
  return {
    deep: typeof runtime.deepToolSchema === "function", input: typeof runtime.userInputToolSchema === "function",
    broker: options.userInput !== undefined, dynamic,
  }
}

// Managed open bundles both member snapshots into its existing receipt.
export function memberSessionSnapshot(input: AgentSessionOptions): unknown {
  const runtime = requireRustRuntime()
  const { packet } = entrySnapshot(input, (view: AgentSessionOptions) => ({
    member: capabilities(view, dynamicTeam(view), runtime),
  }), entryLayout)
  return JSON.parse(packet)
}

export function operationExtras(options: AgentSessionOptions, invocation: Invocation) {
  return { dynamic: dynamicTeam(options), keys: invocationKeys(invocation) }
}

// Capture the caller's references once. Rust sees the immutable graph plus current lease facts.
export function admitInvocation(definition: Definition, options: AgentSessionOptions, input: Invocation,
  runtime: Runtime, lease?: object, extras = operationExtras(options, input)) {
  const programs = options.experimentalPrograms !== undefined
  const supported = admitted.get(options)?.supported ?? admission(
    entrySnapshot(options, "support", entryLayout).packet).supported
  const facts = { ...lease, programs, supported, mode: definition.mode,
    ...capabilities(options, extras.dynamic, runtime) }
  const { packet, value } = entrySnapshot(input, { invocation: facts }, entryLayout, extras.keys)
  const grant = JSON.parse(runtime.admitSessionEntry(packet)) as (Grant & { error?: TeamFault }) | null
  if (grant?.error) throw teamError(grant.error)
  if (grant) return { grant, invocation: value }
  return undefined
}
