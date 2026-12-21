import type { PostToolDecision, ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { resumeHost } from "./host-executor.ts"
import type { Accepted, Payload, Wave } from "./run-lifecycle-wave.ts"

export type Review = { kind: "return"; value: PostToolDecision & { messageText?: string[] | undefined } } | { kind: "throw"; error: number }

export type NotifyResult = (wave: Wave, payload: Payload, signal: AbortSignal) => Accepted | Promise<Accepted>
export type Reviewed = { review: Review; hook?: Accepted }

export function reviewEffects(
  indexes: readonly number[], result: ToolExecutionResult, context: ToolCallContext,
  policies: readonly ToolInterceptor[], errors: unknown[], wave: Wave | undefined,
  notify: NotifyResult, startedAt?: number,
): Reviewed | Promise<Reviewed> {
  type Next = () => Promise<PostToolDecision>
  return toolFlow("review", {
    indexes, result, context, policies, wave, notify, startedAt,
    errors,
    wrapDefault(invoke: Next) { return { defaultReview: () => invoke() }.defaultReview },
    wrapLink(invoke: Next) { return () => invoke() },
    async observe(invoke: Next, accept: (value: PostToolDecision) => Review, fail: (cause: unknown) => Review) {
      try { return accept(await invoke()) }
      catch (error) { return fail(error) }
    },
    publish(review: Review, result: Accepted | Promise<Accepted>) {
      return resumeHost(result, hook => ({ review, hook }))
    },
  })
}
