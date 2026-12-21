import { createTextMessage, ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { History, runAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { expect, it } from "vitest"
import recorded from "../fixtures/parity/agent-loop/model-round-result.json"

it("replays canonical text ends and provider failure precedence", async () => {
  const observed = []
  for (const broken of [false, true]) {
    const history = new History()
    history.append({ kind: "user", message: createTextMessage("provide the answer") })
    const registry = new ModelRegistry()
    registry.registerAdapter(["fixture"], new class extends ModelAdapter {
      async * stream(): AsyncIterable<StreamChunk> {
        yield { type: "block-end", index: 4, block: { type: "text", phase: "commentary", text: "checking" } }
        yield { type: "block-end", index: 7, block: { type: "text", phase: "final-answer", text: "answer" } }
        if (broken) yield {
          type: "block-end", index: 8,
          block: { type: "tool-call", id: ToolCallId("fixture"), name: "unavailable", arguments: "" },
        }
        yield { type: "finish", reason: broken
          ? { kind: "error", failure: { code: "TRANSPORT", message: "fixture stream failed" } }
          : { kind: "stop" } }
      }
    })
    const events: unknown[] = []
    for await (const event of runAgent({
      history, registry, maxTurns: 1, config: { provider: "fixture", model: "m" },
    })) {
      if (event.type === "text-end") events.push({
        index: event.index, text: event.text, phase: event.phase, incomplete: event.incomplete ?? false,
      })
      if (event.type === "span-end" && event.output !== undefined) events.push({
        status: event.status, output: event.output, error: event.error ?? null,
      })
    }
    observed.push({ broken, events })
  }
  expect(observed).toEqual(recorded)
})
