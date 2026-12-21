import { expect, it } from "vitest"
import { ModelAdapter, ModelRegistry, type GenerateOptions, type StreamChunk } from "../../../packages/core/src/index.ts"
import { History } from "../../../packages/core/src/agent/history/history.ts"
import { createTextMessage } from "../../../packages/core/src/message/index.ts"
import { deliverTurn, runTurn } from "../../../packages/core/src/agent/loop/run-turn.ts"

function fixture() {
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      requests.push(request)
      yield { type: "text-delta", index: 0, text: "Checked." }
      yield { type: "finish", reason: { kind: "stop" } }
    }
  }())
  const history = new History()
  const input = history.append({ kind: "user", message: createTextMessage("First input.") })
  const config = { provider: "offline", model: "gpt-6-luna" }
  return { requests, history, input, config, registry }
}

it("keeps one public history across distinct low-level turns", async () => {
  const { requests, history, input, config, registry } = fixture()
  for await (const _event of runTurn({ config, registry, history })) { /* drain */ }
  expect(history.entries()[0]).toBe(input)
  history.append({ kind: "user", message: createTextMessage("Second input.") })
  for await (const _event of runTurn({ config, registry, history })) { /* drain */ }
  expect(history.entries().map(row => row.event.kind)).toEqual(["user", "assistant", "user", "assistant"])
  expect(requests.map(request => request.messages.length)).toEqual([1, 3])
})

it("does not dispatch while the caller is still consuming the opening events", async () => {
  const { requests, history, config, registry } = fixture()
  const iterator = runTurn({ config, registry, history })[Symbol.asyncIterator]()
  expect((await iterator.next()).done).toBe(false)
  expect(requests).toHaveLength(0)
  await iterator.return?.()
  expect(requests).toHaveLength(0)
})

it("the direct delivery path sees public history changes after a hook", async () => {
  const { requests, history, config, registry } = fixture()
  const published: string[] = []
  await deliverTurn({
    config, registry, history, bounds: { maxSteps: 2 },
    hooks: {
      onTurnEnd({ canContinue }) {
        if (canContinue) history.append({ kind: "user", message: createTextMessage("Follow up.") })
      },
    },
  }, async event => { published.push(event.type) })
  expect(requests).toHaveLength(2)
  const latestInput = requests[1]?.messages.findLast(message => message.source.kind === "user")
  expect(latestInput?.content).toEqual([{ type: "text", text: "Follow up." }])
  expect(published.at(-1)).toBe("turn-end")
  expect(published).not.toContain("agent-end")
})

it("keeps the three caller journal snapshots without adding hook events or model calls", async () => {
  async function run(override: boolean) {
    const { requests, history, config, registry } = fixture()
    const snapshot = history.snapshot.bind(history)
    let captures = 0
    if (override) history.snapshot = () => { captures++; return snapshot() }
    const events = []
    for await (const event of runTurn({ history, config, registry })) events.push(event.type)
    expect(requests).toHaveLength(1)
    expect(captures).toBe(override ? 3 : 0)
    return events
  }
  expect(await run(true)).toEqual(await run(false))
})
