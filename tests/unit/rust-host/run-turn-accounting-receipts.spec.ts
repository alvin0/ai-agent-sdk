import { expect, it, vi } from "vitest"
import type { RunAccountingPort } from "../../../packages/core/src/agent/accounting/contracts.ts"
import { History } from "../../../packages/core/src/agent/history/history.ts"
import { runTurn } from "../../../packages/core/src/agent/loop/run-turn.ts"
import { ToolRegistry } from "../../../packages/core/src/agent/tool/registry.ts"
import { ModelAdapter, type GenerateOptions } from "../../../packages/core/src/contract/index.ts"
import { createTextMessage } from "../../../packages/core/src/message/index.ts"
import type { ModelCallReport } from "../../../packages/core/src/observation/report.ts"
import { ToolCallId } from "../../../packages/core/src/primitives/index.ts"
import { ModelRegistry } from "../../../packages/core/src/runtime/registry.ts"
import type { StreamChunk } from "../../../packages/core/src/stream/index.ts"

it("uses one configured accounting receipt before admitting any tool body", async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(["offline"], new class extends ModelAdapter {
    override async *stream(): AsyncGenerator<StreamChunk> {
      yield { type: "block-end", index: 0, block: {
        type: "tool-call", id: ToolCallId("check"), name: "verify", arguments: "{}",
      } }
      yield { type: "finish", reason: { kind: "tool-calls" } }
    }
  }())
  const history = new History()
  history.append({ kind: "user", message: createTextMessage("Verify evidence.") })
  const tools = new ToolRegistry()
  const execute = vi.fn(() => true)
  tools.register({ name: "verify", description: "Verify evidence.", parameters: { type: "object" }, execute })
  const recordModelCall = vi.fn(async (report: ModelCallReport, _request: GenerateOptions) => ({
    report, usageRequired: true, usageUnavailable: false,
  }))
  const startOperation = vi.fn(() => "listen")
  const endOperation = vi.fn()
  const accounting = {
    runId: "accounting-check",
    traceId: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    modelInvocation: {},
    recordModelCall,
    startOperation,
    endOperation,
    usageStop: undefined,
    recordError: vi.fn(),
    finalize: vi.fn(),
  } satisfies RunAccountingPort
  const stream = runTurn({
    history, tools, registry, config: { provider: "offline", model: "gpt-6-luna" },
    accounting,
  })
  const events = []
  for await (const event of stream) events.push(event)
  expect(startOperation).toHaveBeenCalledExactlyOnceWith("turn", { data: { turn: 1, model: "gpt-6-luna" } })
  expect(recordModelCall).toHaveBeenCalledTimes(1)
  expect(endOperation).toHaveBeenCalledExactlyOnceWith("listen", "error", expect.objectContaining({
    data: expect.objectContaining({ steps: 1, toolCalls: 0 }),
    error: expect.objectContaining({ code: "USAGE_REQUIRED" }),
  }))
  expect(execute).not.toHaveBeenCalled()
  expect(events.at(-1)).toMatchObject({ type: "turn-end", outcome: {
    reason: { kind: "error", failure: { code: "USAGE_REQUIRED" } },
  } })
  expect(history.entries()).toEqual(expect.arrayContaining([
    expect.objectContaining({
      event: expect.objectContaining({ kind: "tool-result", result: expect.objectContaining({
        isError: false, meta: { declined: true, reason: "usage-required" },
        content: expect.any(Array),
      }) }),
    }),
  ]))
})
