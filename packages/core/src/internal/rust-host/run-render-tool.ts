import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { JsonValue } from "../../primitives/index.ts"
import type { executionHost, ToolReply } from "./run-engine-tools.ts"
import { toolFlow } from "./tool-host-contract.ts"

type Frame = ReturnType<typeof executionHost.state> & {
  host: typeof executionHost
  tool: ToolDefinition
  args: unknown
  expired: (() => boolean) | undefined
}

function author({ tool, args }: Frame, value: JsonValue | undefined) {
  const render = tool.render
  if (render != null && typeof render !== "function") throw new TypeError("tool.render is not a function")
  const content = render == null ? undefined : Reflect.apply(render, tool, [value, args])
  const metadata = tool.meta
  if (metadata != null && typeof metadata !== "function") throw new TypeError("tool.meta is not a function")
  const meta = metadata == null ? undefined : Reflect.apply(metadata, tool, [value, args])
  const object = meta !== null && typeof meta === "object" && !Array.isArray(meta)
  return { rendered: render != null, content, meta, object }
}

export function renderToolBody(state: Frame, value: unknown): ToolReply {
  const { expired } = state
  const failure = toolFlow<ToolReply | undefined>("renderBody", state, value, expired?.() === true)
  if (failure) return failure
  // Take this snapshot before rendering. An author callback can also conclude the turn.
  const renderedValue = state.tool.omitResultValue
  const { additionalContext, concludesTurn } = state
  const result = { facts: 0, value, renderedValue, additionalContext, concludesTurn }
  let reply
  try { reply = author(state, value as JsonValue | undefined) }
  catch (cause) { return toolFlow("authoredBody", state, result, { failed: true, cause }) }
  if (reply.rendered || reply.meta !== undefined) return toolFlow("authoredBody", state, result, reply)
  return { ...result, content: undefined, meta: undefined } as ToolReply
}
