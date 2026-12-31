import type { MemoryStoreRequest, MemoryStoreCompletion, MemoryStoreDescriptor, StoreFailure } from "./run-receipts.ts"
export type { MemoryStoreRequest, MemoryStoreCompletion, MemoryStoreDescriptor } from "./run-receipts.ts"
import type { MemoryStore } from "../../agent/memory/persistence-types.ts"
import { AgentMemory, type AgentMemorySnapshot } from "../../agent/memory/memory.ts"
import type { SdkLogger } from "../../logging/types.ts"
import { deepFreeze } from "../../primitives/freeze.ts"
import { timedScope } from "./run-abort-scope.ts"
import { beginCoreCapabilityOperation } from "../../platform/capability-operation.ts"
import type { RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"

export function ownedMemoryStore(configuration?: RuntimeSessionConfiguration) {
  const captured = configuration?.ownedMemoryStore
  if (captured === undefined) return undefined
  const { binding, timeoutMs } = captured
  const scope: MemoryStoreDescriptor["scope"] = binding.scope.kind === "fixed" ?
    { kind: "fixed", key: (binding.scope as { key: string }).key } :
    { kind: "conversation", namespace: (binding.scope as { namespace: string }).namespace }
  const descriptor = { bindingId: binding.bindingId, requirement: binding.requirement, scope, timeoutMs }
  return { store: binding.store, descriptor }
}

type Store = Pick<MemoryStore, "load" | "commit"> & Partial<Pick<MemoryStore, "id">>
type Request = MemoryStoreRequest & { bindingId?: string | undefined }
type Failure = [code: string, aborted: boolean]

function logging(request: Request, store: Store, logger: SdkLogger) {
  const { bindingId, action } = request
  if (bindingId === undefined) return
  const operation = beginCoreCapabilityOperation(logger, "core-memory-store", action)
  const fields = { memoryStoreId: store.id!, memoryBindingId: bindingId, action }
  return {
    started: () => logger.info(`Memory ${action} started`, { ...fields }),
    end({ result }: MemoryStoreCompletion) {
      const problem = toolPolicy<Failure | null>("broker", { op: "store", load: action === "load", result })
      if (!problem) {
        const detail = action === "load" ? { outcome: result.status } : {}
        logger.info(`Memory ${action} completed`, { ...fields, ...detail })
        operation.success()
        return
      }
      const [code, aborted] = problem
      if (aborted) operation.abort()
      else operation.fail({ code })
      logger.error(`Memory ${action} failed`, { ...fields, code })
    },
  }
}

function invalid(): never { throw new TypeError("Invalid memory store result") }

function object(value: unknown): object {
  if (value === null || typeof value !== "object" || Array.isArray(value)) invalid()
  return value
}

// The outer store receipt is data. Snapshot items follow AgentMemory's ordinary property reads.
function ownData(value: object, key: string, optional = false): unknown {
  const field = Object.getOwnPropertyDescriptor(value, key)
  if (optional && field === undefined) return
  if (!field || !("value" in field)) invalid()
  return field.value
}

function storedText(value: object, key: string) {
  const text = ownData(value, key)
  if (typeof text !== "string") invalid()
  return text
}

function journal(value: object, max: number, expected: number): AgentMemorySnapshot {
  const version = ownData(value, "version")
  const array = ownData(value, "items")
  if (version !== expected || !Array.isArray(array)) invalid()
  const length = ownData(array, "length")
  if (typeof length !== "number" || !Number.isSafeInteger(length) || length < 0 || length > max) invalid()
  const items = []
  for (let i = 0; i < length; i++) {
    const row = object(ownData(array, String(i)))
    items.push({ id: storedText(row, "id"), kind: storedText(row, "kind"), content: storedText(row, "content"),
      createdAt: storedText(row, "createdAt"), updatedAt: storedText(row, "updatedAt") })
  }
  const explicitOriginalObjective = ownData(value, "explicitOriginalObjective", true)
  if (explicitOriginalObjective !== undefined && explicitOriginalObjective !== true) invalid()
  return { version, items, explicitOriginalObjective } as AgentMemorySnapshot
}

function complete(request: Request, value: unknown): MemoryStoreCompletion {
  const { id, action } = request
  if (action === "load" && value === undefined) return {
    kind: "memoryStoreLoaded", id, result: { status: "not-found" } }
  const reply = object(value)
  const keys = Reflect.ownKeys(reply).map(key => typeof key === "string" ? key : null)
  const version = toolPolicy<number | null>("broker", { op: "envelope", load: action === "load", keys })
  if (version === null) invalid()
  const revision = storedText(reply, "revision")
  if (action === "commit") return { kind: "memoryStoreSaved", id, result: { status: "committed", revision } }
  const snapshot = ownData(reply, "snapshot")
  const data = request.bindingId === undefined ? journal(object(snapshot), request.maxItems, version) :
    AgentMemory.fromSnapshot(snapshot as AgentMemorySnapshot).snapshot()
  return { kind: "memoryStoreLoaded", id, result: { status: "loaded", revision, snapshot: data } }
}

/** Cancellation competes with adoption of the store's promise, including on synchronous failure. */
export async function performMemoryStore(request: Request, store: Store, caller: AbortSignal, logger: SdkLogger) {
  const evidence = logging(request, store, logger)
  const timer = timedScope(caller, request.timeoutMs)
  const { signal } = timer
  let dispatched = false
  let reply: MemoryStoreCompletion
  try {
    signal.throwIfAborted()
    evidence?.started()
    const cancel = timer.cancellation()
    const options = { signal, logger }
    const task = new Promise<unknown>(resolve => {
      if (request.action === "load") {
        dispatched = true
        resolve(store.load(request.key, options))
      } else {
        const { expectedRevision, snapshot } = request.input
        const input = Object.freeze({ key: request.key, expectedRevision, snapshot: deepFreeze(snapshot) })
        signal.throwIfAborted()
        dispatched = true
        resolve(store.commit(input, options))
      }
    })
    const result = await Promise.race([task, cancel])
    signal.throwIfAborted()
    reply = complete(request, result)
  } catch {
    const facts = { callerAborted: caller.aborted, operationAborted: signal.aborted, dispatched }
    const result: StoreFailure = { status: "failed", facts }
    const { id } = request
    reply = request.action === "load" ? { kind: "memoryStoreLoaded", id, result } :
      { kind: "memoryStoreSaved", id, result }
  } finally { timer.close() }
  evidence?.end(reply)
  return reply
}
