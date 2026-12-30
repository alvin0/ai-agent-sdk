import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { it, expect } from "vitest"
import {
  CONTEXT_WINDOW_EXCEEDED_CODE, createUserMessage, estimateContextTokens, estimateMessageTokens,
  isContextWindowExceededError,
} from "@alvin0/ai-agent-sdk-core"
import { estimateTokens } from "@alvin0/ai-agent-sdk-core/embedding"
import { estimateTextBlockTokens, estimateTextTokens, truncateMiddleToTokens } from "@alvin0/ai-agent-sdk-core/tools"

const diagnostics = [
  "CONTEXT_WINDOW_EXCEEDED", "maximum supported context length", "Input is too long for this model",
  "messages are too large for this model's context window", "HTTP 400: context_length_exceeded",
  "context length", "prompt rate exceeded", "too many requests", "request exceeded\ncontext",
  "input " + "🌏".repeat(19) + " exceeds context", "input " + "🌏".repeat(20) + " exceeds context",
  "input " + "🌏".repeat(21) + " exceeds context", "max\u00a0context window", "xcontext-window-overflow",
]
const tools = [{ name: "search", description: "lookup 🌏", parameters: { type: "object" as const } }]
const system = "an instruction"
const texts = ["", "αβ🌏", "界".repeat(17), "a🌏🙂ż".repeat(68), "start\r\n" + "Z".repeat(550) + " end"]

function measure(text: string) {
  const message = createUserMessage({ source: { kind: "user" }, content: [
    { type: "text", text },
    { type: "image", detail: "low", source: { kind: "base64", mediaType: "image/png", data: "YQ==" } },
    { type: "text", text: "ok" },
  ] })
  const messages = [message, message]
  const cuts = [0, 1, 8, 31, 64, 200].map(limit => ({ limit, ...truncateMiddleToTokens(text, limit) }))
  return { text, embedding: estimateTokens(text), output: estimateTextTokens(text), cuts,
    blocks: estimateTextBlockTokens(message.content), message: estimateMessageTokens(message),
    plain: estimateContextTokens({ messages }), full: estimateContextTokens({ system, messages, tools }) }
}

function exercise() {
  const errors = diagnostics.map(detail => ({ detail, overflow: isContextWindowExceededError(detail) }))
  return { code: CONTEXT_WINDOW_EXCEEDED_CODE, errors, measurements: texts.map(measure) }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "estimates.json"), "utf8"))

it("counts message, tool output and embedding tokens and classifies context errors", () => {
  expect(exercise()).toEqual(expected)
})
