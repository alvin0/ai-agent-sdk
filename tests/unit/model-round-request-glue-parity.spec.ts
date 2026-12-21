import { createTextMessage, MessageId, ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { History, runAgent } from "@alvin0/ai-agent-sdk-core/agent"
import { expect, it } from "vitest"
import recorded from "../fixtures/parity/agent-loop/model-round-request.json"

it("replays request projection and telemetry across a rejected checkpoint", async () => {
  const history = new History()
  const registry = new ModelRegistry()
  const messages = (options: GenerateOptions) => options.messages?.map(message => message.id)
  const original = { ...createTextMessage("original"), id: MessageId("original") }
  const additional = { ...createTextMessage("additional"), id: MessageId("additional") }
  history.append({ kind: "user", message: original })
  const actions: unknown[] = []
  const marker = new Error("first checkpoint failed")
  let checkpoints = 0
  registry.registerAdapter(["fixture"], new class extends ModelAdapter {
    async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      actions.push(["stream", messages(options)])
      yield { type: "block-end", index: 0, block: { type: "text", text: "done" } }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  })
  for await (const event of runAgent({
    registry, history, maxTurns: 1, config: { provider: "fixture", model: "m" },
    hooks: {
      beforeStep(context) {
        actions.push(["before", context.phase, context.messages.map(message => message.id)])
        return { kind: "proceed", prepend: [additional] }
      },
      checkpoint(context) {
        if (context.kind !== "before-model-request") return
        actions.push(["checkpoint", messages(context.request)])
        if (++checkpoints === 1) throw marker
      },
      onRequestError(context) {
        actions.push(["retry", context.failure.code, context.failure.message])
        return "retry"
      },
    },
  })) {
    if (event.type === "span-start" && event.kind === "chat") actions.push(["span", event.input])
  }
  expect(actions).toEqual(recorded)
})
