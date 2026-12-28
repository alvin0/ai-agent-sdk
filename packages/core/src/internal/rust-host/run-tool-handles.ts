import { toolFlow } from "./tool-host-contract.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { SdkLogger } from "../../logging/types.ts"
import { executionHost, parseJson, type toolFaultSink } from "./run-engine-tools.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runToolDeadline } from "./run-tool-deadline.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export const programHandles = () => ({ retained: new Map(), closes: new Map(), deadlines: new Map() })

export function toolHandles(
  run: { signal: AbortSignal; fault: ReturnType<typeof toolFaultSink>; teardown: () => number
    logContext?: { runId: string; conversationId: string; logger?: SdkLogger } },
  programs: typeof programHandles | undefined,
) {
  const { signal, fault, teardown } = run
  return { signal, fault, get logContext() { return run.logContext }, teardown, parseJson,
    executionHost: { ...executionHost, fault }, runAbortScope, runToolDeadline, requireRustRuntime,
    retireTimer: undefined as ((slot: number) => void) | undefined,
    forget: undefined as ((slot: number, head?: unknown) => void) | undefined,
    prepared: new Map(), book: undefined, scopeHandle: undefined,
    started: new Map(), names: new Map(), programs: programs?.(),
    timers: new Map(), inFlightTools: new Set(), scope() { return this.scopeHandle },
    release() { toolFlow("leaseRelease", this) },
    missing: (live: boolean) => effectReceipt("missingArgument", live) }
}
