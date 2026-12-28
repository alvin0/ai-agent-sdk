import { performWire } from "./host-executor.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { MemoryStoreRequest, MemoryStoreCompletion, MemoryStoreDescriptor } from "./run-receipts.ts"
export type { MemoryStoreRequest, MemoryStoreCompletion, MemoryStoreDescriptor } from "./run-receipts.ts"
import type { MemoryStore } from "../../agent/memory/persistence-types.ts"
import type { SdkLogger } from "../../logging/types.ts"
import { deepFreeze } from "../../primitives/freeze.ts"
import { timedScope } from "./run-abort-scope.ts"
import { beginCoreCapabilityOperation } from "../../platform/capability-operation.ts"
import type { RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"

export function ownedMemoryStore(configuration?: RuntimeSessionConfiguration) {
  const captured = configuration?.ownedMemoryStore
  if (captured === undefined) return undefined
  type Binding = NonNullable<NonNullable<RuntimeSessionConfiguration["ownedMemoryStore"]>["binding"]>
  return effectReceipt<{ store: Binding["store"]; descriptor: MemoryStoreDescriptor } | undefined>(
    "memoryDescriptor", captured,
  )
}

/** Run the captured store callback and return its result or actual cancellation facts. */
export function performMemoryStore(
  request: MemoryStoreRequest,
  store: Pick<MemoryStore, "load" | "commit">,
  caller: AbortSignal,
  logger: SdkLogger,
): Promise<MemoryStoreCompletion> {
  return effectReceipt("performMemory", request, store, caller, logger, performWire, { timedScope, deepFreeze,
    beginCoreCapabilityOperation })
}
