import { requireRustRuntime } from "../rust-runtime/index.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import { constructingWorkers, profileStore, workerProfiles } from "./session-bindings.ts"
import { sessionFlow } from "./session-flow.ts"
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
const admitted = new WeakMap<object, object>()
// A grant belongs to an idle session lease and one method. A different
// options object, busy lease or nonempty invocation always enters admission.
const permits = new WeakMap<object, { options: AgentSessionOptions; method: string; grant: object }>()
export function admissionHost(): object {
  return {
    ...profileStore(), admitted, permits, constructingWorkers, entryLayout, entrySnapshot, invocationKeys,
    sessionInputs,
  }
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

export function captureSessionEntry<T>(input: AgentSessionOptions, create?: (view: AgentSessionOptions) => object) {
  const definition = constructingWorkers.get(input)
  const { packet, value } = entrySnapshot(input, (view: AgentSessionOptions) => {
    const worker = definition && sessionFlow(profileStore, "profileFacts", definition, view)
    if (create) return { create: { options: create(view), worker } }
    return worker ? { worker } : "options"
  }, entryLayout)
  const plan = admission<T>(packet)
  const options = normalized(value, plan)
  sessionInputs(options, plan.supported)
  if (plan.profile) workerProfiles.set(options, plan.profile)
  return { options, plan: plan.construction }
}

export function captureSessionOptions(input: AgentSessionOptions): AgentSessionOptions {
  return captureSessionEntry(input).options
}

// Managed open bundles both member snapshots into its existing receipt.
export function memberSessionSnapshot(input: AgentSessionOptions): unknown {
  return sessionFlow(admissionHost, "memberSnapshot", input)
}
