import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { defineTool, experimentalNestedToolPort, History, runTurn, ToolRegistry } from "@alvin0/ai-agent-sdk-core/agent"
import { requireRustRuntime } from "../../../packages/core/src/internal/rust-runtime/index.ts"

function launch(log: string[], signal?: AbortSignal) {
  const registry = new ModelRegistry()
  let round = 0
  registry.registerAdapter(["fixture"], new class extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      if (++round <= 3) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("outer-" + round), name: "program", arguments: JSON.stringify({ row: round }),
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "block-end", index: 0, block: { type: "text", text: "done" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  })
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: "read", description: "Read", parameters: {}, execute() { log.push("child"); return 7 },
  }))
  tools.register(defineTool({
    name: "program", description: "Program", parameters: {},
    parse(input) {
      const row = (input as { row: number }).row
      log.push("parse " + row)
      if (row === 1) throw new Error("first rejected")
      return row
    },
    isConcurrencySafe(row) { log.push("mode " + row); return row === 2 },
    async execute(row, context) {
      log.push("execute " + row)
      const reply = await experimentalNestedToolPort(context)!.call("read", {})
      return reply.ok ? reply.value : reply.code
    },
  }))
  const history = new History()
  const stream = runTurn({
    config: { provider: "fixture", model: "script" }, history, registry, tools,
    ...signal ? { signal } : {},
    experimentalPrograms: [{ tool: "program", allow: ["read"], maxCalls: 1, exposure: "code-only" }],
  })
  return { stream, history }
}

it("preserves staged callback order across parser and classifier rejection", async () => {
  for (const signal of [undefined, new AbortController().signal]) {
    const log: string[] = []
    const { stream, history } = launch(log, signal)
    for await (const event of stream) if (event.type === "tool-call") log.push("published")
    expect(log).toEqual(["published", "parse 1", "published", "parse 2", "mode 2",
      "published", "parse 3", "mode 3", "execute 3", "child"])
    const results = history.entries().map(row => row.event).filter(event => event.kind === "tool-result")
    expect(results).toHaveLength(3)
    expect(JSON.stringify(results[0])).toContain("first rejected")
    expect(JSON.stringify(results[1])).toContain("must be exclusive")
    expect(results[2]).toMatchObject({ result: { value: 7 } })
  }
})

it("does not parse or execute a reserved program if the consumer leaves at publication", async () => {
  const log: string[] = []
  const { stream } = launch(log)
  for await (const event of stream) if (event.type === "tool-call") {
    log.push("published")
    break
  }
  expect(log).toEqual(["published"])
})

it("opens the port exactly once, after successful parsing and exclusive classification", async () => {
  const runtime = requireRustRuntime() as unknown as {
    AgentSessionEngine: { prototype: { openExclusiveProgram(id: number): string } }
  }
  const proto = runtime.AgentSessionEngine.prototype
  const open = proto.openExclusiveProgram
  const log: string[] = []
  const spy = vi.spyOn(proto, "openExclusiveProgram").mockImplementation(function (this: typeof proto, id) {
    log.push("open")
    return open.call(this, id)
  })
  try {
    for await (const _ of launch(log).stream) { /* drain */ }
    expect(log).toEqual(["parse 1", "parse 2", "mode 2", "parse 3", "mode 3", "open", "execute 3", "child"])
  } finally {
    spy.mockRestore()
  }
})
