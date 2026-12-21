import { requireToolRuntime, toolPolicy } from "../../agent/tool/rust-tool.ts"

interface Contract {
  callbacks: {
    unclassified: boolean
    outcome: { result: "returned"; fault: "threw"; timedOut: "timedOut" }
    fault: "fault"
    admittedFailure: false
    emptyBlock: string
    replacementVerdict: { kind: "invalidArguments" }
    continueValue: "value"
  }
  reviewDefault: { kind: "accept" }
  payloadRaw: string[]
  childError: string
  classifierFailure: boolean
  consumerStopped: string
  programDone: string
  invalidSlot: string
  cancelled: { code: string; message: string }
  emptyArguments: string
  emptyMessage: string
  limit: number
  programClosed: string
  nestedClosed: string
  continuationClosed: string
  invalidReplacement: { kind: "deny"; reason: string }
  missing: Record<"after" | "hook" | "replacement" | "broker" | "pending" | "before" | "continuation" | "permission" |
    "denied" | "around" | "request" | "generation" | "argument" | "tool" | "value", string>
}

const contracts = new WeakMap<object, Contract>()
export function toolContract(): Contract {
  const runtime = requireToolRuntime()
  let contract = contracts.get(runtime)
  if (!contract) {
    contract = toolPolicy<Contract>("hostContract", null)
    contracts.set(runtime, contract)
  }
  return contract
}

type Entries = Record<"classify" | "execute" | "add" | "render" | "outcome" | "review" | "before" | "around" | "reserve" | "watch" | "capability" | "link"
  | "prepareEffects" | "prepareCall" | "failure" | "hostMessage" | "serverFacts" | "serverTool" | "describe" | "exception"
  | "drain" | "dispose" | "takeSlot" | "publish" | "wave"
  | "programOpen" | "programStart" | "programLoad" | "programRelease"
  | "programResult" | "authorityGeneration" | "authoritySource" | "authorityPlain"
  | "authorityContext" | "authorityParse" | "authorityReplace" | "authorityPrepare"
  | "authorityPlainBody" | "authorityExecute"
  | "authorityPolicy" | "authorityAround" | "capture"
  | "timerFire" | "timerCheck" | "timerRead" | "timerRace" | "timerFinish" | "timerWatch"
  | "request" | "deny" | "perform" | "broker" | "permission", (...args: unknown[]) => unknown>
const live = new WeakMap<object, Entries>()

export function toolFlow<T>(method: keyof Entries, a?: unknown, b?: unknown, c?: unknown): T {
  const runtime = requireToolRuntime()
  let entries = live.get(runtime)
  if (!entries) {
    entries = runtime.coreJsGlue("toolFlow", []) as Entries
    live.set(runtime, entries)
  }
  return entries[method](a, b, c) as T
}
