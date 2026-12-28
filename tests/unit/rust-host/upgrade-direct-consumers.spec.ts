import { it, expect } from "vitest"
import { ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { runAgent, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { direct, entries } from "./upgrade-direct-fixture"
import { batch, Script, tool } from "./upgrade-fixture"

function stream(entry: typeof entries[number], calls: string[]) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([batch()]))
  const tools = new ToolRegistry()
  tools.register(tool(() => calls.push("tool")))
  const config = { provider: "p", model: "gpt-6-luna" }
  return (entry === "runTurn" ? runTurn : runAgent)({ registry, config, tools, history: direct(entry).history })
}

async function consuming(entry: typeof entries[number]) {
  const calls: string[] = []
  async function* events() { yield* stream(entry, calls) }
  for await (const event of events()) {
    if (event.type === "tool-call") break
  }
  const source = stream(entry, [])
  const a = source[Symbol.asyncIterator]()
  const b = source[Symbol.asyncIterator]()
  try {
    const values = await Promise.all([a.next(), b.next(), a.next()])
    return [calls, values.map(row => row.done ? "end" : row.value.type)]
  } finally { await Promise.all([a.return?.(), b.return?.()]) }
}

it("supports a forwarding generator and multiple independent consumers", async () => {
  expect([await consuming("runTurn"), await consuming("runAgent")]).toMatchInlineSnapshot(`
    [
      [
        [],
        [
          "span-start",
          "span-start",
          "turn-start",
        ],
      ],
      [
        [
          "tool",
        ],
        [
          "agent-start",
          "agent-start",
          "span-start",
        ],
      ],
    ]
  `)
})
