import { expect, it, vi } from "vitest"
import {
  AgentSdkError, ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { AgentRunError, defineAgent, defineTool } from "../../../packages/core/src/agent/index.ts"
import { LifecycleHookStop } from "../../../packages/core/src/internal/rust-host/agent-hook-stop.ts"

const injected = vi.hoisted(() => ({ failure: undefined as object | undefined }))

// Rust decides which error a finished run reports. Put each failure kind into
// the terminal packet of a real run and check the public error.
vi.mock("../../../packages/core/src/internal/rust-host/run-engine-history-packet.ts", async load => {
  const actual = await load<{ decodeRunPublication(packet: string): unknown }>()
  return { ...actual, decodeRunPublication(packet: string) {
    const publication = actual.decodeRunPublication(packet) as { response?: unknown; failure?: object }
    if (publication.response !== undefined && injected.failure) publication.failure = injected.failure
    return publication
  } }
})

const registry = new ModelRegistry()
registry.registerAdapter(["offline"], new class extends ModelAdapter {
  override async *stream(): AsyncGenerator<StreamChunk> {
    yield { type: "text-delta", index: 0, text: "Done" }
    yield { type: "finish", reason: { kind: "stop" } }
  }
}())
const agent = defineAgent({
  id: "failures", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
})

async function failWith(failure: object | undefined): Promise<unknown> {
  injected.failure = failure
  const session = agent.createSession({ registry })
  try {
    return await session.run("Go.").then(() => undefined, (error: unknown) => error)
  } finally {
    injected.failure = undefined
    await session.close()
  }
}

it("keeps a run without a failure successful", async () => {
  expect(await failWith(undefined)).toBeUndefined()
})

it.each([
  ["runtime-aborted", AgentSdkError, "RUNTIME_OPERATION_ABORTED", "Runtime operation was aborted"],
  ["usage-required", Error, "USAGE_REQUIRED", "provider usage is required by the configured run policy"],
  ["audit-unavailable", Error, "OBSERVABILITY_AUDIT_UNAVAILABLE",
    "audit observation checkpoint failed after run finalization"],
  ["event-buffer-overflow", AgentSdkError, "LEDGER_LIMIT_EXCEEDED",
    "public run event buffer exceeded its resource limit"],
] as const)("reports %s with its fixed cause", async (kind, type, code, message) => {
  const error = await failWith({ kind }) as AgentRunError
  expect(error).toBeInstanceOf(AgentRunError)
  expect(error).toMatchObject({ code, message })
  expect(error.cause).toBeInstanceOf(type)
  expect((error.cause as object).constructor).toBe(type)
  expect(error.cause).toMatchObject({ code, message })
  expect(error.report).toMatchObject({ status: expect.any(String) as string })
})

it.each([
  [{ kind: "memory", code: "MEMORY_STORE_FAILED", message: "store" }, AgentSdkError, "MEMORY_STORE_FAILED", "store"],
  [{ kind: "history-limit", message: "history is full" }, RangeError, "AGENT_RUN_FAILED", "history is full"],
  [{ kind: "lifecycle-stopped", message: "stopped" }, LifecycleHookStop, undefined, "stopped"],
  [{ kind: "program-tool-choice", message: "choice" }, TypeError, "AGENT_RUN_FAILED", "choice"],
  [{ kind: "invalid-reply", message: "bad reply" }, TypeError, "AGENT_RUN_FAILED", "bad reply"],
  [{ kind: "invalid-continuation" }, TypeError, "AGENT_RUN_FAILED",
    "Turn continuation requires app-sourced user messages"],
] as const)("reports $kind with its cause", async (failure, type, code, message) => {
  const error = await failWith(failure) as AgentRunError
  expect(error).toBeInstanceOf(AgentRunError)
  expect(error.message).toBe(message)
  expect(error.cause).toBeInstanceOf(type)
  expect((error.cause as Error).message).toBe(message)
  expect(error.code).toBe(code ?? (error.cause as { code?: string }).code ?? "AGENT_RUN_FAILED")
})

it("reports the value that a host callback threw", async () => {
  const thrown = Object.assign(new Error("offline"), { code: "HOST_OFFLINE" })
  const calls = new ModelRegistry()
  let round = 0
  calls.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      if (round++ > 0) {
        yield { type: "finish", reason: { kind: "stop" } }
        return
      }
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId("call"), name: "check", arguments: "{}",
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const check = defineTool({
    name: "check", description: "Check.", parameters: { type: "object" }, execute: () => "ok",
  })
  const session = agent.createSession({ registry: calls, tools: [check],
    interceptors: [{ name: "policy", before() { throw thrown } }] })
  const error = await session.run("Go.").then(result => result, (value: unknown) => value) as AgentRunError
  expect(error).toBeInstanceOf(AgentRunError)
  expect(error).toMatchObject({ code: "HOST_OFFLINE", message: "offline" })
  expect(error.cause).toBe(thrown)
  await expect(session.run("Again.")).resolves.toBeDefined()
  await session.close()
})
