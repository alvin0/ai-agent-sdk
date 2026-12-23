import { constructingWorkers, profileStore } from "./session-bindings.ts"
import { sessionFlow } from "./session-flow.ts"
import { entrySnapshot } from "./entry-snapshot.ts"
import { resolveImageRetention, imagePlaceholderHandle } from "../../agent/history/image-retention.ts"
import { resolveToolErrorRendering } from "../../agent/tool/errors.ts"
import type { AgentRuntimeLimits, AgentSessionOptions } from "../../agent/session-contract.ts"

import { captureInterceptor } from "./tool-capture.ts"

const entryLayout = {
  elementCapture: new Map([["interceptors", captureInterceptor]]),
  opaque: new Set(["registry", "history", "approvals", "spillStore", "signal", "userInput", "observation",
    "experimentalCodeMode", "snapshot", "memory", "experimentalPrograms", "observationResource"]),
  arrays: new Set(["tools"]),
  shallow: new Set(["team", "tools", "skills", "interceptors", "runtimeLimits", "contextSections", "compaction", "hooks"]),
  members: new Map([["estimator", ["id", "estimate"]]]),
  receivers: new Set(["estimator"]), descriptors: new Set<PropertyKey>(), symbols: [],
  brands: [(value: object) => value instanceof RegExp],
}
const admitted = new WeakMap<object, object>()
// A grant belongs to an idle session lease and one method. A different
// options object, busy lease or nonempty invocation always enters admission.
const permits = new WeakMap<object, { options: AgentSessionOptions; method: string; grant: object }>()
export function admissionHost(): object {
  return {
    ...profileStore(), admitted, permits, constructingWorkers, entryLayout, entrySnapshot,
    imagePlaceholderHandle, resolveImageRetention, resolveToolErrorRendering,
    leasePairs(lease: object, live: object, reusable: object) {
      const facts = { ...lease, ...live } as Record<string, unknown>
      return Object.entries(reusable).flatMap(([key, expected]) => [facts[key], expected])
    },
  }
}
export function captureRuntimeLimits(runtimeLimits?: AgentRuntimeLimits): Readonly<AgentRuntimeLimits> {
  return sessionFlow(admissionHost, "limits", { runtimeLimits })
}
export function captureSessionOptions(input: AgentSessionOptions): AgentSessionOptions {
  return sessionFlow(admissionHost, "options", input)
}
// Managed open bundles both member snapshots into its existing receipt.
export function memberSessionSnapshot(input: AgentSessionOptions): unknown {
  return sessionFlow(admissionHost, "memberSnapshot", input)
}
