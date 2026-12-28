import { toolFlow } from "./tool-host-contract.ts"
import type { Wave, Receipt, Accepted } from "./run-receipts.ts"
export type { Wave, Receipt, Accepted } from "./run-receipts.ts"
import type { LifecycleHooksConfig } from "./agent-hook-registry.ts"
import { captureHookSources } from "./agent-hooks.ts"
import type { HookBaseInput, HookEventName, HookRegistration } from "../../agent/hooks/types.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { performWire } from "./host-executor.ts"
import { timedScope } from "./run-abort-scope.ts"
import { runStamp } from "./run-model-io.ts"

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
  HookEventName, CapturedRegistration["onFailure"], unknown, unknown, number | undefined, string | null,
]

type Registration = { callbacks: CapturedRegistration[]; metadata: HookCapture[] }

export function captureLifecycle(config: LifecycleHooksConfig) {
  return lifecycleInstance(toolFlow<Registration>("registerHooks", captureHookSources(config)))
}

export function lifecycleInstance({ callbacks, metadata }: Registration) {
  const state = { ready: undefined, controller: undefined, closed: false }
  return {
    callbacks, metadata,
    get signal(): AbortSignal | undefined { return toolFlow("hookInbox", state, "signal") },
    completeBackground(receipt: Receipt) { toolFlow("hookInbox", state, "complete", receipt) },
    drain(): Receipt[] | undefined { return toolFlow("hookInbox", state, "drain") },
    close() { toolFlow("hookInbox", state, "close") },
  }
}

export function performLifecycleWave(
  callbacks: readonly CapturedRegistration[], parameters: Parameters,
): Accepted | Promise<Accepted> {
  return effectReceipt("wave", callbacks, parameters, performWire, { timedScope, runStamp })
}
