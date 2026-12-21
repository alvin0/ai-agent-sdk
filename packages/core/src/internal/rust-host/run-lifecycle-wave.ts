import type { Wave, Receipt, Accepted } from "./run-receipts.ts"
export type { Wave, Receipt, Accepted } from "./run-receipts.ts"
import type { LifecycleHooksConfig } from "./agent-hook-registry.ts"
import { captureHookSources } from "./agent-hooks.ts"
import type { HookBaseInput, HookEventName, HookRegistration } from "../../agent/hooks/types.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { performWire } from "./host-executor.ts"
import { timedScope } from "./run-abort-scope.ts"

export type Payload = Omit<HookBaseInput, "hookEventName" | "signal"> & Record<string, unknown>

type Parameters = {
  wave: Wave
  payload: Payload
  foreground: AbortSignal
  background: AbortSignal | undefined
  awaitForegroundTeardown?: boolean | undefined
  retain(value: unknown): number
  completeBackground(receipt: Receipt): void
}

type CapturedRegistration = HookRegistration<HookEventName>

type HookCapture = readonly [
  HookEventName, CapturedRegistration["onFailure"], unknown, unknown, number | undefined,
]

// Keep opaque handles out of JSON, including objects with custom toJSON.
function scalar(value: unknown) {
  return value === undefined || typeof value === "string" || typeof value === "boolean" ? value : {}
}

/** One positional callback table. Rust assigns the corresponding HookId and
 * interprets the pattern, failure behavior and timeout on registry admission. */
export function captureLifecycle(config: LifecycleHooksConfig) {
  const callbacks: CapturedRegistration[] = []
  const metadata: HookCapture[] = []
  for (const source of captureHookSources(config)) {
    for (const [event, rows] of Object.entries(source) as [HookEventName, readonly CapturedRegistration[]][]) {
      for (const row of rows) {
        const { onFailure, async: background, matcher, timeoutMs } = row
        callbacks.push(row)
        metadata.push([event, onFailure, scalar(background), scalar(matcher), timeoutMs])
      }
    }
  }
  return lifecycleInstance({ callbacks, metadata })
}

// Worker templates share callback identities, but each session has its own background receipts.
export function lifecycleInstance({ callbacks, metadata }: {
  callbacks: CapturedRegistration[]; metadata: HookCapture[]
}) {
  // The session signal survives individual runs. A reset installs a fresh capture.
  let controller: AbortController | undefined
  let closed = false
  let ready: Receipt[] | undefined
  return {
    callbacks, metadata,
    get signal(): AbortSignal | undefined {
      if (!closed) controller ??= new AbortController()
      return controller?.signal
    },
    completeBackground(receipt: Receipt) {
      if (!closed) (ready ??= []).push(receipt)
    },
    drain() {
      const batch = ready
      ready = undefined
      return batch
    },
    close() {
      closed = true
      controller?.abort()
      ready = undefined
    },
  }
}

export function performLifecycleWave(
  callbacks: readonly CapturedRegistration[], parameters: Parameters,
): Accepted | Promise<Accepted> {
  return effectReceipt("wave", callbacks, parameters, performWire, { timedScope })
}
