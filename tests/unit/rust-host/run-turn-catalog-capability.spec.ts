import { expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { History, defineTool, runTurn, type ToolCatalog } from "@alvin0/ai-agent-sdk-core/agent"

it("pins an application catalog after the previous tool finishes and before opening the next model request", async () => {
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["fixture"], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      requests.push(options)
      if (requests.length < 3) {
        const name = requests.length === 1 ? "first" : "second"
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId(name), name, arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "block-end", index: 0, block: { type: "text", text: "finished" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  })
  const executeSecond = vi.fn(() => 2)
  const second = defineTool({
    name: "second", description: "Second generation", parameters: { type: "object" },
    execute: executeSecond,
  })
  let active = defineTool({
    name: "first", description: "First generation", parameters: { type: "object" },
    execute: () => { active = second; return 1 },
  })
  const pin = vi.fn((): ToolCatalog => {
    const tool = active
    return {
      get: name => name === tool.name ? tool : undefined,
      has: name => name === tool.name,
      names: () => [tool.name],
      schemas: () => [{ name: tool.name, description: tool.description, parameters: tool.parameters }],
      executionMode: () => "exclusive",
    }
  })
  const tools: ToolCatalog = {
    experimentalForRequest: pin,
    get: () => { throw new Error("Catalog was not pinned") },
    has: () => false,
    names: () => [],
    schemas: () => [],
    executionMode: () => "exclusive",
  }
  const history = new History()
  for await (const _ of runTurn({
    history, registry, config: { provider: "fixture", model: "script" }, tools,
  })) { /* The model requests and retained results are the public observations. */ }
  expect(pin).toHaveBeenCalledTimes(3)
  expect(requests.map(request => request.tools?.map(tool => tool.name))).toEqual([["first"], ["second"], ["second"]])
  expect(executeSecond).toHaveBeenCalledTimes(1)
  expect(history.entries().filter(({ event }) => event.kind === "tool-result").map(({ event }) => event))
    .toMatchObject([{ result: { value: 1 } }, { result: { value: 2 } }])
})
