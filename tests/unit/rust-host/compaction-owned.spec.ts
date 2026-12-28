import { readFileSync } from "node:fs"
import { expect, it } from "vitest"
import { MessageId, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineAgent, History } from "@alvin0/ai-agent-sdk-core/agent"

function setup(custom = false, abort?: AbortController, maxSummaryRequestBytes?: number, summaryTimeoutMs?: number) {
  const history = new History()
  for (let i = 0; i < 4; i++) {
    history.append({
      kind: "user", message: {
        id: MessageId("note-" + i), role: "user", source: { kind: "user" },
        content: [
          { type: "text", text: ((custom ? "résumé📝" : "word ") + i).repeat(220) },
          ...custom && i === 0 ? [{ type: "image" as const, source: { kind: "file" as const, fileId: "chart~compaction-source-1" } }] : [],
        ],
      },
    })
  }
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["benchmark", "archive"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(options)
      if (summaryTimeoutMs !== undefined) {
        const signal = options.signal!
        if (!signal.aborted) await new Promise<void>(done =>
          signal.addEventListener("abort", () => done(), { once: true }))
        signal.throwIfAborted()
      }
      const text = "A checked summary."
      yield { type: "text-delta", index: 0, text }
      abort?.abort()
      yield { type: "block-end", index: 0, block: { type: "text", text } }
      yield { type: "usage", usage: { inputTokens: 10, outputTokens: 1, totalTokens: 11 } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const session = defineAgent({
    id: "arch16", provider: "benchmark", model: "gpt-6-luna", mode: "basic",
    instructions: "Check the local record.",
    compaction: {
      ...summaryTimeoutMs === undefined ? {} : { summaryTimeoutMs },
      auto: false, maxInputTokens: 100, retainTokens: 10, compactionRetries: 0,
      ...maxSummaryRequestBytes === undefined ? {} : { maxSummaryRequestBytes },
      maxOverflowRetries: 1, maxSummaryTokens: 512,
      ...custom && { summarizationProvider: "archive", summarizationModel: "gpt-6-luna" },
    },
  }).createSession({ registry, history })
  return { session, requests, history }
}

it("preserves the TS 65bdc1d summary request, result and replacement bytes", async () => {
  const { session, requests, history } = setup()
  try {
    const result = await session.compact()
    if (!result) throw Error("Missing checkpoint")
    const ids = new Map<string, string>()
    const actual = JSON.stringify([requests, result, history.snapshot(), history.entries(), history.surface()], (k, v) => {
      if (k === "at") return "<time>"
      if (v === result.compactionId) return "<attempt>"
      if (v === "agent-compaction:" + result.compactionId) return "agent-compaction:<attempt>"
      if (k === "id" && typeof v === "string" && !v.startsWith("note-")) {
        if (!ids.has(v)) ids.set(v, "<id-" + ids.size + ">")
        return ids.get(v)
      }
      return v
    })
    expect(actual).toBe(readFileSync(new URL("../fixtures/compaction-65bdc1d.json", import.meta.url), "utf8"))
  } finally { await session.close() }
})

it("tells the summary the objective of a supplied history, also when nobody read the memory", async () => {
  const { session, requests } = setup()
  try {
    await session.compact()
    expect(requests[0]?.messages[0]?.source).toEqual({ kind: "app", producer: "agent-task-memory" })
  } finally { await session.close() }
})

it("sends one image-free request to the configured summary provider", async () => {
  const { session, requests, history } = setup(true)
  try {
    expect((await session.compact())?.summary).toBe("A checked summary.")
    expect(requests.map(r => r.provider)).toEqual(["archive"])
    expect(JSON.stringify(requests)).not.toContain("chart~compaction-source-1")
    expect(JSON.stringify(history.snapshot())).toContain("chart~compaction-source-1")
    await session.run("Continue.")
    expect(requests[1]?.messages.some(m => JSON.stringify(m).includes("A checked summary."))).toBe(true)
  } finally { await session.close() }
})

it("does not publish a checkpoint if cancellation arrives during the summary", async () => {
  const controller = new AbortController()
  const { session, requests, history } = setup(false, controller)
  try {
    const before = history.surface()
    await expect(session.compact({ signal: controller.signal })).rejects.toMatchObject({ name: "AbortError" })
    expect(requests).toHaveLength(1)
    expect(history.surface()).toEqual(before)
  } finally { await session.close() }
})

it("charges the prepared summary once at the exact UTF-8 request boundary", async () => {
  const reference = setup(true)
  let bytes: number
  try {
    await reference.session.compact()
    const options = reference.requests[0]
    if (!options) throw Error("Missing summary request")
    bytes = Buffer.byteLength(JSON.stringify({ ...options, signal: undefined }))
  } finally { await reference.session.close() }
  for (const limit of [bytes, bytes - 1]) {
    const { session, requests } = setup(true, undefined, limit)
    try {
      if (limit === bytes) {
        expect((await session.compact())?.summary).toBe("A checked summary.")
        expect(requests).toHaveLength(1)
      } else {
        await expect(session.compact()).rejects.toMatchObject({ code: "MODEL_REQUEST_TOO_LARGE" })
        expect(requests).toHaveLength(0)
      }
    } finally { await session.close() }
  }
})

it("cancels the adapter with a timeout error when the summary takes too long", async () => {
  const { session, requests } = setup(false, undefined, undefined, 100)
  try {
    await expect(session.compact()).rejects.toBeDefined()
    expect(requests).toHaveLength(1)
    expect(requests[0]?.signal?.reason).toMatchObject({ name: "TimeoutError", message: "The operation was aborted due to timeout" })
  } finally { await session.close() }
})
