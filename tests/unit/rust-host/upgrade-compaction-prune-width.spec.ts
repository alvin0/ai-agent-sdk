import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createMessage, createTextMessage, createToolResultMessage, ModelRegistry, ToolCallId,
} from "@alvin0/ai-agent-sdk-core"
import { History, ContextCompactor, resolveCompactionConfig } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, Script } from "./upgrade-fixture"

async function exercise(maxToolResultChars: number) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([answer("done")]))
  const history = new History()
  const callId = ToolCallId("read")
  const text = "📚ab".repeat(300) + "🌍"
  history.append({ kind: "user", message: createTextMessage("remember ".repeat(200)) })
  history.append({ kind: "assistant", message: createMessage({
    role: "assistant", source: { kind: "model", provider: "p", model: "test" },
    content: [{ type: "tool-call", id: callId, name: "read", arguments: "{}" }],
  }) })
  const content = [{ type: "text" as const, text }]
  history.append({ kind: "tool-result", callId,
    message: createToolResultMessage({ callId, content, isError: false }),
    result: { isError: false, value: text, content },
  })
  history.append({ kind: "user", message: createTextMessage("last") })
  const compactor = new ContextCompactor({
    registry, history: () => history, system: () => "x", tools: () => [],
    config: () => ({ provider: "p", model: "test" }),
    policy: resolveCompactionConfig({ auto: false, maxInputTokens: 100, retainTokens: 100,
      maxToolResultChars, compactionRetries: 0 }),
  })
  await compactor.compactNow()
  return history.messages().flatMap(message => message.content)
    .flatMap(block => block.type === "tool-result" ? block.content : [])
    .flatMap(block => block.type === "text" ? [block.text] : [])
}

it("prunes by code point at both ends even when the cut touches a surrogate pair", async () => {
  const rows = [await exercise(7), await exercise(49)]
  const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
  const path = join(dirname(parity), "compaction_prune_width.json")
  expect(rows).toEqual(JSON.parse(readFileSync(path, "utf8")))
})
