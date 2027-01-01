import { requireToolRuntime } from "../../agent/tool/rust-tool.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import type { PreToolDecision, PostToolDecision } from "../../agent/tool/pipeline-contract.ts"

type Entries = Record<"hookFault" | "authored" | "leaseStore" | "leaseCapability" | "classify"
  | "renderBody" | "authoredBody" | "afterAround"
  | "bodyFailed" | "execute" | "add" | "outcome" | "bodyResult" | "deadline" | "capability" | "link"
  | "prepareEffects" | "fault" | "singlePrepare"
  | "programOpen" | "programStart" | "programLoad" | "programRelease"
  | "controlTool" | "authorityGeneration" | "attach" | "programFacts"
    | "programAdmission" | "authorityParse" | "capture"
  | "dispatchCapture"
    | "defaults", (...args: unknown[]) => unknown>
const live = new WeakMap<object, Entries>()

export function toolEntries(): Entries {
  const runtime = requireToolRuntime()
  let entries = live.get(runtime)
  if (!entries) {
    entries = runtime.coreJsGlue("toolFlow", []) as Entries
    live.set(runtime, entries)
  }
  return entries
}

export function toolFlow<T>(method: keyof Entries, a?: unknown, b?: unknown, c?: unknown): T {
  return toolEntries()[method](a, b, c) as T
}


interface Contract {
  teardownMs: number
  payloadRaw: readonly string[]
  observation: {
    keys: (keyof import("../../observation/index.ts").CorrelationContext)[]
    duplicate: string
    invalid: string
    unavailable: { status: string; durable: boolean; boundary: string; reason: string }
    unreadable: import("../../observation/index.ts").SafeErrorRecord
  }
  emptyArguments: string
  emptyMessage: string
  policyComplete: string
  hookEvents: readonly import("../../agent/hooks/types.ts").HookEventName[]
  hookTimeout: { automatic: "auto"; message: string; name: string }
  stepPhase: Record<string, string>
  limit: number
  lossy: [string, string]
  invalidContent: string
  invalidHookOutput: string
  missing: Record<string, string>
  invalidReplacement: PreToolDecision
  reviewDefault: PostToolDecision
  callbacks: {
    admittedFailure: false; replacementVerdict: { kind: "invalidArguments" }; emptyBlock: string; invalidAround: string
  }
}
let contract: Contract | undefined
export function toolContract() {
  return contract ??= toolPolicy<Contract>("hostContract", {})
}

export function missing(key: string): never { throw new Error(toolContract().missing[key]) }
