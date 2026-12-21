import { toolContract } from "./tool-host-contract.ts"
import type { ToolReply } from "./run-engine-tools.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { ContentBlock } from "../../message/index.ts"
import type { JsonValue } from "../../primitives/index.ts"
import { jsonDescriptorFacts } from "../../primitives/json-check.ts"

import { hostMessage } from "./tool-arguments.ts"

export function concurrency(tool: ToolDefinition, args: unknown): boolean {
  const { callbacks, classifierFailure } = toolContract()
  try {
    const classify = tool.isConcurrencySafe
    if (classify === undefined) return callbacks.unclassified
    return classify.call(tool, args) === true
  } catch {
    return classifierFailure
  }
}

export function renderResult(
  contract: ReturnType<typeof toolContract>,
  tool: ToolDefinition, args: unknown, value: JsonValue | void, additionalContext: ContentBlock[], concludesTurn: boolean,
  expired?: () => boolean,
): ToolReply {
  const elapsed = expired?.() === true
  if (elapsed) return { error: { ...contract.cancelled } }
  const facts = value === undefined ? 0 : jsonDescriptorFacts(value)
  if (facts !== 0) return { facts, uncapturedTool: `${tool.name}` }
  const result = value === undefined ? undefined : value
  const renderedValue = tool.omitResultValue
  try {
    return {
      facts, value: result, renderedValue, additionalContext, concludesTurn,
      content: tool.render?.(result, args), meta: tool.meta?.(result, args),
    }
  } catch (error) {
    return {
      facts, value: renderedValue ? undefined : result, renderedValue, additionalContext, concludesTurn,
      renderError: hostMessage(error),
    }
  }
}
