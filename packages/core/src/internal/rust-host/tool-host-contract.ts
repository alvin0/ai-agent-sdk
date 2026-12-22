import { requireToolRuntime } from "../../agent/tool/rust-tool.ts"

type Entries = Record<"policySetup" | "policyClose" | "leaseStore" | "leaseCapability" | "leaseRelease" | "classify" | "execute" | "add" | "outcome" | "review" | "before" | "around" | "aroundNext" | "deadline" | "aroundClose" | "aroundFinish" | "aroundPerform" | "watch" | "capability" | "link"
  | "prepareEffects" | "prepareCall" | "fault" | "singleSetup" | "singleOpen" | "singleBody" | "singleFinish"
  | "programOpen" | "programStart" | "programLoad" | "programRelease"
  | "registerHooks" | "hookInbox" | "childStep" | "childFailure" | "authorityGeneration" | "attach" | "programFacts" | "programQuestion" | "programReply" | "programAdmission" | "authorityParse" | "capture"
  | "timerOpen" | "timerArm" | "timerWait" | "timerDispose" | "hookTiming" | "hookResult" | "hookExpired" | "dispatchCapture" | "defaults"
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
