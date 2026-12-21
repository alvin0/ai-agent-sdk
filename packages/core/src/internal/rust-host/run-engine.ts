import { captureProfile, constructingWorkers, workerProfiles, type OpenReceipt, type RunBinding } from "./session-bindings.ts"
import { sessionFlow } from "./session-flow.ts"
import { entrySnapshot } from "./entry-snapshot.ts"
import { resolveImageRetention, imagePlaceholderHandle } from "../../agent/history/image-retention.ts"
import { resolveToolErrorRendering } from "../../agent/tool/errors.ts"
import type { AgentInvocationOptions, AgentRuntimeLimits, AgentSessionOptions } from "../../agent/session-contract.ts"
import type { AgentDefinition, DefinedAgent } from "../../agent/define/definition.ts"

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
// Keep the captured JS identities with the options admission, including
// nested data used after a promise turn. Replacing options changes the key.
function sessionView(options: AgentSessionOptions, supported?: boolean) {
  const { registry, trace, lifecycleHooks, team, runtimeLimits } = options
  return { supported, registry, traceId: trace?.traceId, lifecycleHooks, team,
    maxModelRequestBytes: runtimeLimits?.maxModelRequestBytes, userInputTimeoutMs: runtimeLimits?.userInputTimeoutMs }
}
const admitted = new WeakMap<object, ReturnType<typeof sessionView>>()
interface Grant {
  open?: OpenReceipt
  reusable?: Record<string, number | boolean> | null
  error?: { name: "RangeError" | "TypeError"; message: string }
  busy?: "compact" | "busy"
  run: RunBinding
  history: boolean; memory: boolean; independent: boolean; track: boolean
  strictInput?: { image: boolean; document: boolean }
}
// A grant belongs to an idle session lease and one method. A different
// options object, busy lease or nonempty invocation always enters admission.
const permits = new WeakMap<object, { options: AgentSessionOptions; method: string; grant: Grant }>()
function host() {
  return {
    admitted, permits, constructingWorkers, workerProfiles, sessionView,
    snapshot: (input: object, purpose: unknown, keys?: (string | symbol)[]) => entrySnapshot(input, purpose, layout, keys),
    workerSnapshot: (input: AgentSessionOptions, worker: DefinedAgent) => entrySnapshot(input,
      (options: AgentSessionOptions) => ({ worker: captureProfile(worker, options) }), layout),
    dynamic: (options: AgentSessionOptions) => options.team?.team.filterCatalog !== undefined,
    leaseFacts(lease: { sealed?: boolean }, keys: PropertyKey[], dynamic: boolean, reusable: object) {
      const live: Record<string, unknown> = { ...lease, sealed: !!lease.sealed, keys: keys.length, dynamic }
      const pairs: unknown[] = []
      for (const [key, expected] of Object.entries(reusable)) pairs.push(live[key], expected)
      return pairs
    },
    invocationSnapshot: (input: object, keys: (string | symbol)[], lease: object, programs: boolean, supported: boolean,
      definition: AgentDefinition, options: AgentSessionOptions, runtime: SchemaBinding, dynamic: boolean) =>
      entrySnapshot(input, { invocation: { ...lease, programs, supported, ...capabilities(definition, options, runtime, dynamic) } }, layout, keys),
    resolveImageRetention, resolveToolErrorRendering,
    normalized: (value: object, patch: object) => Object.freeze({ ...value, ...patch }),
  }
}
export function sessionInputs(options: AgentSessionOptions): ReturnType<typeof sessionView> {
  return admitted.get(options) ?? sessionFlow(host, "inputs", options)
}
export function captureRuntimeLimits(runtimeLimits?: AgentRuntimeLimits): Readonly<AgentRuntimeLimits> {
  return sessionFlow(host, "limits", { runtimeLimits })
}
export function captureSessionOptions(input: AgentSessionOptions): AgentSessionOptions {
  return sessionFlow(host, "options", input)
}
export function validRunGuards(input: AgentRuntimeLimits): boolean {
  return sessionFlow(host, "guards", input)
}
export function retainAdmission(session: object, options: AgentSessionOptions, method: string, grant: Grant) {
  sessionFlow(host, "retain", session, options, method, grant)
}

export function admitInvocation(definition: AgentDefinition, options: AgentSessionOptions,
  invocation: AgentInvocationOptions, runtime: SchemaBinding, lease?: {
    existing: boolean; closed: boolean; foreign: boolean; sealed: boolean | undefined
    active: boolean; observer: boolean; runtime: boolean; overlay: boolean; [key: string]: unknown
  }, session?: object, method?: string): { grant: Grant; invocation: AgentInvocationOptions } | undefined {
  return sessionFlow(host, "invocation", definition, options, invocation, runtime, lease, session, method)
}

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
