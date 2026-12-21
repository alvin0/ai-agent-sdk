import { expect, it } from "vitest"
import { ToolCallId } from "../../packages/core/src/index.ts"
import { dispatchToolCall, type ToolInterceptor } from "../../packages/core/src/agent/tool/pipeline.ts"
import { ToolRegistry } from "../../packages/core/src/agent/tool/registry.ts"
import { ToolError } from "../../packages/core/src/agent/tool/errors.ts"
import recorded from "../fixtures/parity/tool/pipeline-glue.json"

it("replays interceptor order, replacement, validation, and callback identity", async () => {
  const calls: string[] = []
  const catalog = new ToolRegistry()
  const fatal = ToolError.fatal("cannot continue", "FIXTURE_FATAL")
  const signal = new AbortController().signal
  catalog.register({
    name: "probe", description: "Run a local fixture.", parameters: { type: "object" },
    parse(args) {
      calls.push("parse")
      return args
    },
    execute(args) {
      calls.push("execute")
      if ((args as { fatal?: boolean }).fatal) throw fatal
      return "original"
    },
  })
  const policy: ToolInterceptor = {
    name: "fixture",
    async before(_call, next) {
      calls.push("before")
      return await next()
    },
    async around(_call, next) {
      calls.push("around-enter")
      const result = await next()
      calls.push("around-exit")
      return result
    },
    async after(_call, _result, next) {
      calls.push("after")
      await next()
      return { kind: "replace", content: [{ type: "text", text: "visible" }], meta: { fixture: true } }
    },
  }
  const dispatch = (rawArguments: string) => dispatchToolCall({
    call: { callId: ToolCallId("pipeline-fixture"), toolName: "probe", rawArguments },
    position: { turn: 1, step: 1 }, signal, catalog, interceptors: [policy],
  })
  const replacement = await dispatch("{}")
  const order = calls.splice(0)
  const invalid = await dispatch("{")
  const invalidCalls = calls.splice(0)
  const rejected: unknown = await dispatch('{"fatal":true}').catch((error: unknown) => error)
  const actual = {
    order, replacement: JSON.parse(JSON.stringify(replacement)) as unknown,
    invalid, invalidCalls, fatalCalls: calls, keptIdentity: rejected === fatal,
  }
  expect(actual).toEqual(recorded)
})
