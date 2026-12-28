import { afterEach, expect, it, vi } from "vitest"
import { ModelAdapter, ModelRegistry, ToolCallId, type StreamChunk } from "@alvin0/ai-agent-sdk-core"
import { History, ToolRegistry, defineTool, runTurn, type ToolInterceptor } from "@alvin0/ai-agent-sdk-core/agent"

afterEach(() => vi.useRealTimers())

it.each(["before", "around"] as const)("charges %s, checkpoint and body work to one deadline", async phase => {
  vi.useFakeTimers()
  const stages: string[] = []
  const timer = (ms: number) => new Promise<void>(resolve => { setTimeout(resolve, ms) })
  const registry = new ModelRegistry()
  class Fixture extends ModelAdapter {
    private calls = 0
    override async *stream(): AsyncIterable<StreamChunk> {
      if (this.calls++ === 0) {
        yield { type: "block-end", index: 0, block: {
          type: "tool-call", id: ToolCallId("budgeted"), name: "test", arguments: "{}",
        } }
        yield { type: "finish", reason: { kind: "tool-calls" } }
      } else {
        yield { type: "block-end", index: 0, block: { type: "text", text: "done" } }
        yield { type: "finish", reason: { kind: "stop" } }
      }
    }
  }
  registry.registerAdapter(["fixture"], new Fixture())
  const tools = new ToolRegistry()
  let bodyAbort: unknown
  tools.register(defineTool({
    name: "test", description: "Wait for the remaining pipeline budget", parameters: { type: "object" },
    async execute(_input, { signal }) {
      stages.push("body")
      return new Promise<string>((_resolve, reject) => signal.addEventListener("abort", () => {
        bodyAbort = signal.reason
        reject(bodyAbort)
      }, { once: true }))
    },
  }))
  const policies: ToolInterceptor[] = [{
    name: phase,
    ...(phase === "before" ? {
      async before(...[_context, next]: Parameters<NonNullable<ToolInterceptor["before"]>>) {
        stages.push("before")
        await timer(6)
        return next()
      },
    } : {
      async around(...[_context, next]: Parameters<NonNullable<ToolInterceptor["around"]>>) {
        stages.push("around")
        await timer(6)
        return next()
      },
    }),
    async after(_context, _result, next) {
      stages.push("after")
      return next()
    },
  }]
  const history = new History()
  const launched = (async () => {
    for await (const _ of runTurn({
      registry, history, tools, config: { provider: "fixture", model: "script" },
      bounds: { maxToolDurationMs: 10, toolTeardownTimeoutMs: 10 },
      interceptors: policies,
      hooks: { async checkpoint(context) {
        if (context.kind === "before-tool-dispatch") {
          stages.push("checkpoint")
          await timer(2)
        }
      } },
    })) { /* drain the typed events */ }
  })()
  await vi.advanceTimersByTimeAsync(9)
  expect(stages).toEqual(phase === "before" ? ["before", "checkpoint", "body"] : ["checkpoint", "around", "body"])
  expect(bodyAbort).toBeUndefined()
  await vi.advanceTimersByTimeAsync(4)
  await launched
  expect(bodyAbort).toMatchObject({ name: "TimeoutError" })
  // The review of a late call sees its timeout, as in 0.1.19.
  expect(stages.at(-1)).toBe("after")
  const result = history.entries().find(({ event }) => event.kind === "tool-result")
  expect(result?.event).toMatchObject({
    kind: "tool-result", result: { isError: true, error: { code: "TOOL_TIMEOUT" } },
  })
})
