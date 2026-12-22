import { toolFlow } from "./tool-host-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { SdkLogger } from "../../logging/types.ts"
import { executionHost, parseJson, type toolFaultSink } from "./run-engine-tools.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runToolDeadline } from "./run-tool-deadline.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export const programHandles = () => ({ retained: new Map(), closes: new Map(), deadlines: new Map() })

export function toolHandles(
  signal: AbortSignal, programs: typeof programHandles | undefined, fault: ReturnType<typeof toolFaultSink>,
  run: { logContext?: { runId: string; conversationId: string; logger?: SdkLogger } },
  teardown: () => number,
) {
  return { signal, fault, get logContext() { return run.logContext }, teardown, parseJson, executionHost, runAbortScope, runToolDeadline, requireRustRuntime,
    retireTimer: undefined, forget: undefined, prepared: new Map(), book: undefined, scopeHandle: undefined, started: new Map(), programs: programs?.(),
    timers: new Map(), inFlightTools: new Set(), scope() { return this.scopeHandle },
    release() { toolFlow("leaseRelease", this) },
    missing: (live: boolean) => effectReceipt("missingArgument", live) }
}
