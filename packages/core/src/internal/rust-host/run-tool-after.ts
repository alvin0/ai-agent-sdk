import type { PostToolDecision, ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import { toolContract } from "./tool-host-contract.ts"
import { continuationResult } from "./tool-continuation.ts"

export type Review = { kind: "return"; value: PostToolDecision & { messageText?: string[] | undefined } } | { kind: "throw"; error: number }

/** Run the selected user callbacks without suspending their synchronous next() calls. */
function reviewToolResult(
  contract: ReturnType<typeof toolContract>,
  indexes: readonly number[],
  result: ToolExecutionResult,
  context: ToolCallContext,
  policies: readonly ToolInterceptor[],
  errors: unknown[],
): Review | Promise<Review> {
  if (indexes.length === 0) return { kind: "return", value: { ...contract.reviewDefault } }
  let invoke: (() => Promise<PostToolDecision>) | undefined
  const end = () => Promise.resolve({ ...contract.reviewDefault })
  const input = continuationResult(result, contract)
  for (let index = indexes.length - 1; index >= 0; index--) {
    const policy = policies[indexes[index]!]
    const callback = policy?.after
    if (callback === undefined) throw new Error(contract.missing.after)
    const next: () => Promise<PostToolDecision> = invoke ?? end
    invoke = () => callback.call(policy, context, input, next)
  }
  return observeReview(contract, invoke!, errors, input)
}

async function observeReview(contract: ReturnType<typeof toolContract>,
  invoke: () => Promise<PostToolDecision>, errors: unknown[], result: ToolExecutionResult): Promise<Review> {
  try {
    // Read the callback result in finalizeToolCall order. The first block
    // list supplies diagnostic text and need not equal the published list.
    const { callbacks, reviewDefault } = contract
    const verdict = await invoke()
    if (verdict.kind === "accept") {
      return { kind: "return", value: { ...reviewDefault } }
    }
    const diagnostic = (block: import("../../message/index.ts").ContentBlock) =>
      block.type === "text"
        ? block.text : callbacks.emptyBlock
    const replace = verdict.kind === "replace"
    if (!replace) {
      const blocked = verdict as Extract<PostToolDecision, { kind: "block" }>
      const messageText = blocked.feedback.map(diagnostic)
      const code = blocked.code
      return { kind: "return", value: {
        kind: "block", messageText, ...(code === undefined ? {} : { code }), feedback: blocked.feedback,
      } }
    }
    const replacement = verdict as Extract<PostToolDecision, { kind: "replace" }>
    const messageText = result.isError ? replacement.content.map(diagnostic) : undefined
    const content = replacement.content
    const meta = replacement.meta !== undefined ? { meta: replacement.meta! } : {}
    return { kind: "return", value: { kind: "replace", messageText, content, ...meta } }
  } catch (error) {
    return { kind: "throw", error: errors.push(error) - 1 }
  }
}

import type { Accepted, Payload, Wave } from "./run-lifecycle-wave.ts"

export type NotifyResult = (wave: Wave, payload: Payload, signal: AbortSignal) => Accepted | Promise<Accepted>
export type Reviewed = { review: Review; hook?: Accepted }

export function reviewEffects(
  indexes: readonly number[], result: ToolExecutionResult, context: ToolCallContext,
  policies: readonly ToolInterceptor[], errors: unknown[], wave: Wave | undefined,
  notify: NotifyResult, startedAt?: number,
): Reviewed | Promise<Reviewed> {
  const contract = toolContract()
  const finish = (review: Review): Reviewed | Promise<Reviewed> => {
    if (review.kind === "throw" || wave === undefined) return { review }
    const { callId, toolName, args, turn, step, signal, parentCallId } = context
    const output = notify(wave, {
      fields: { toolCallId: callId, toolName, args, turn, step, result,
        ...(parentCallId === undefined ? {} : { parentCallId }) },
      toolClock: { start: startedAt, end: startedAt === undefined ? undefined : performance.now() },
    }, signal)
    return output instanceof Promise ? output.then(hook => ({ review, hook })) : { review, hook: output }
  }
  const review = reviewToolResult(contract, indexes, result, context, policies, errors)
  return review instanceof Promise ? review.then(finish) : finish(review)
}
