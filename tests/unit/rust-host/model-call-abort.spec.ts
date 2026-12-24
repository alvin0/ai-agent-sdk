import { describe, expect, it } from "vitest"
import {
  ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from "../../../packages/core/src/index.ts"
import { defineAgent, type AgentRunError } from "../../../packages/core/src/agent/index.ts"
import type { ModelInvocationContext } from "../../../packages/core/src/observation/index.ts"

const usage = { inputTokens: 5, outputTokens: 2, totalTokens: 7 }
const text = (value: string): StreamChunk => ({ type: "text-delta", index: 0, text: value })
const stop: StreamChunk = { type: "finish", reason: { kind: "stop" } }
type Reaction = (signal: AbortSignal) => AsyncIterable<StreamChunk>

const aborted = (signal: AbortSignal) => new Promise<void>(resolve => {
  if (signal.aborted) resolve()
  else signal.addEventListener("abort", () => { resolve() }, { once: true })
})

// The first call sends some chunks and then waits until someone stops the run.
class Waiting extends ModelAdapter {
  readonly requests: string[] = []
  constructor(readonly chunks: StreamChunk[], readonly react: Reaction, readonly attempt = false) { super() }

  override async *stream(input: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
    this.requests.push(input.messages.slice(1).flatMap(message =>
      message.content.map(block => (block as { text?: string }).text ?? block.type)).join("|"))
    if (this.requests.length > 1) { yield text("ok"); yield stop; return }
    if (this.attempt) await context?.startProviderAttempt?.({
      provider: "offline", model: "gpt-6-luna", method: "POST", origin: "https://offline.invalid",
    })
    yield* this.chunks
    yield* this.react(input.signal!)
  }
}

const reactions = {
  async *throws(signal) { await aborted(signal); throw signal.reason },
  async *reports(signal) {
    await aborted(signal)
    yield { type: "finish", reason: { kind: "aborted", failure: { message: "secret abort text", code: "ABORTED" } } }
  },
  async *ends(signal) { await aborted(signal) },
  async *bills(signal) { await aborted(signal); yield { type: "usage", usage } },
} satisfies Record<string, Reaction>

async function abort(adapter: Waiting, onEvent?: () => void) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], adapter)
  const session = defineAgent({
    id: "aborted", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
  }).createSession({ registry })
  const controller = new AbortController()
  setTimeout(() => { controller.abort(new Error("stop")) }, 40)
  const error = await session.run("Go.", {
    signal: controller.signal, ...(onEvent ? { onEvent } : {}),
  }).then(() => { throw new Error("the run must stop") }, (reason: AgentRunError) => reason)
  return { session, report: error.report!, record: error.report?.modelCalls[0] }
}

describe("a model call that the application stops", () => {
  it.each([undefined, () => {}])("keeps the text that arrived before (%o)", async onEvent => {
    const adapter = new Waiting([text("Hello "), text("world")], reactions.throws)
    const { session } = await abort(adapter, onEvent)
    await session.run("Next.")
    expect(adapter.requests[1]).toContain("Go.|Hello world|")
  })

  it("keeps no part of a tool call", async () => {
    const adapter = new Waiting([
      text("Hi"), { type: "tool-call-delta", index: 1, id: ToolCallId("call"), name: "check", argumentsDelta: "{" },
    ], reactions.throws)
    const { session } = await abort(adapter)
    await session.run("Next.")
    expect(adapter.requests[1]).toContain("Go.|Hi|")
    expect(adapter.requests[1]).not.toContain("tool-call")
  })

  it.each([
    ["throws", { status: "aborted", finishReason: "aborted", error: { code: "UNKNOWN" } }],
    ["reports", { status: "aborted", finishReason: "aborted", error: { code: "ABORTED" } }],
    ["bills", { status: "aborted" }],
    ["ends", { status: "unknown", error: { code: "OPERATION_TERMINAL_MISSING" } }],
  ] as const)("is recorded with its usage when the adapter %s", async (reaction, expected) => {
    const { report, record } = await abort(new Waiting([text("Hi"), { type: "usage", usage }], reactions[reaction]))
    expect(record).toMatchObject({ ...expected, coverage: "complete", reported: usage, authoritative: true })
    expect(report.usage).toMatchObject({ reported: usage, authoritative: true })
    expect(JSON.stringify(report)).not.toContain("secret abort text")
  })

  it("ends the attempt that the adapter left open", async () => {
    const { record } = await abort(new Waiting([text("Hi")], reactions.throws, true))
    expect(record?.attempts).toMatchObject([{
      attemptNumber: 1, status: "aborted", dispatchState: "unknown", coverage: "missing", error: { code: "UNKNOWN" },
    }])
  })
})
