import type { OpenRun, Reply, Action } from "./run-effect-ports.ts"
import type { Completion } from "./run-protocol.ts"
import type { PostToolDecision, ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { ToolExecutionResult } from "../../agent/tool/definition.ts"
import { toolFlow, toolContract, missing } from "./tool-host-contract.ts"
import { resumeHost } from "./host-executor.ts"
import type { Accepted, Payload, Wave } from "./run-lifecycle-wave.ts"
import type { ToolFault } from "./run-protocol.ts"
import type { Failure } from "./run-interceptors.ts"
import { toolWave } from "./run-pipeline-timer.ts"
import { settlesWithin } from "./run-host-wait.ts"
import { stageTeardown } from "./run-settlement.ts"
import { executionHost } from "./run-engine-tools.ts"

type RecordResult = { kind: "accepted"; result: ToolExecutionResult; undefinedFields?: string[][] }
export type Review = { kind: "return"; value: RecordResult | PostToolDecision & { messageText?: string[] | undefined } }
  | { kind: "throw" } & Failure

export type NotifyResult = (wave: Wave, payload: Payload, signal: AbortSignal) => Accepted | Promise<Accepted>
export type Reviewed = { review: Review; hook?: Accepted }

function undefinedFields(result: object): string[][] | undefined {
  const paths: string[][] = []
  const ancestors = new WeakSet<object>()
  function read(value: object, path: string[]) {
    if (ancestors.has(value)) return
    ancestors.add(value)
    for (const key of Object.keys(value)) {
      const field = Object.getOwnPropertyDescriptor(value, key)
      if (!field || !("value" in field)) continue
      const item: unknown = field.value
      if (item === undefined) paths.push([...path, key])
      else if (item !== null && typeof item === "object") read(item, [...path, key])
    }
    ancestors.delete(value)
  }
  read(result, [])
  return paths.length ? paths : undefined
}

export function reviewEffects(
  indexes: readonly number[], result: ToolExecutionResult, context: ToolCallContext,
  policies: readonly ToolInterceptor[], fault: (cause: unknown) => ToolFault, wave: Wave | undefined,
  notify: NotifyResult, startedAt?: number, host = executionHost,
): Reviewed | Promise<Reviewed> {
  function publish(review: Review): Reviewed | Promise<Reviewed> {
    if (!wave || review.kind === "throw") return { review }
    const { callId: toolCallId, toolName, args, turn, step, signal, parentCallId } = context
    const fields = { toolCallId, toolName, args, turn, step, result,
      ...(parentCallId === undefined ? {} : { parentCallId }) }
    const toolClock = { start: startedAt, end: startedAt === undefined ? undefined : performance.now() }
    return resumeHost(notify(wave, { fields, toolClock }, signal), hook => ({ review, hook }))
  }
  if (!indexes.length) return publish({ kind: "return", value: { ...toolContract().reviewDefault } })
  result = continuation(result)
  const defaultReview = () => Promise.resolve({ ...toolContract().reviewDefault })
  const next = chain(indexes, defaultReview, (index, next) => {
    const policy = policies[index]
    const callback = policy?.after
    if (callback === undefined) missing("after")
    if (!callable(callback)) return () => callback.call(policy, context, result, next)
    const bound = callback.bind(policy, context, result)
    return () => bound(next)
  })
  async function observe(): Promise<Review> {
    try { return captureReview(await next(), result, host) }
    catch (error) { return { ...toolFlow<ToolFault>("hookFault", { fault }, error), kind: "throw" } }
  }
  return observe().then(publish)
}

// Legacy host objects expose a call method. A function can shadow its own call property.
export function callable(value: unknown): boolean { return typeof value === "function" }

export function chain<T>(indexes: readonly number[], end: () => Promise<T>,
  link: (index: number, next: () => Promise<T>) => () => Promise<T>) {
  return indexes.reduceRight((next, index) => link(index, next), end)
}

export function continuation(result: ToolExecutionResult): ToolExecutionResult {
  if (result.isError === true || Object.hasOwn(result, "value")) return result
  return { ...result, value: undefined }
}

function captureReview(verdict: PostToolDecision, result: ToolExecutionResult, host: typeof executionHost): Review {
  const diagnostic = (block: ToolExecutionResult["content"][number]) =>
    block.type === "text" ? block.text : toolContract().callbacks.emptyBlock
  if (verdict.kind === "accept") {
    verifyResult(host, result)
    const paths = undefinedFields(result)
    return { kind: "return", value: { kind: "accepted", result, ...(paths && { undefinedFields: paths }) } }
  }
  if (verdict.kind === "replace") {
    const messageText = result.isError ? verdict.content.map(diagnostic) : undefined
    const raw = verdict.content
    const extra = verdict.meta === undefined ? {} : { meta: verdict.meta }
    const content = toolFlow<typeof raw>("authored", host, raw, extra.meta)
    return { kind: "return", value: { kind: "replace", messageText, content, ...extra } }
  }
  const messageText = verdict.feedback.map(diagnostic)
  const code = verdict.code
  const feedback = toolFlow<typeof verdict.feedback>("authored", host, verdict.feedback)
  return { kind: "return", value: { kind: "block", messageText, ...(code !== undefined && { code }), feedback } }
}

// Read the outline first. Both structured copy and JSON must be possible before publishing.
export function verifyResult(host: typeof executionHost & { nested?: boolean }, result: ToolExecutionResult) {
  const failed = result.isError
  const content = result.content
  if (failed && Array.isArray(content) && content.length === 1 && content[0]?.type === "text") {
    void result.error.message
  }
  if (!host.nested) readBlocks(content)
  try {
    JSON.stringify(result)
    host.detachedFrozen(result)
  } catch (cause) {
    const [message, code] = toolContract().lossy
    throw host.ToolError.fatal(message, code, { cause })
  }
}

function readBlocks(content: ToolExecutionResult["content"]) {
  if (!Array.isArray(content)) {
    void content.reduce
    throw new TypeError(toolContract().invalidContent)
  }
  for (const block of content) if (block.type === "text") void block.text.length
}

export function review(run: OpenRun, effect: Action<"toolAfter">): Reply {
  const { leases } = run
  const { slot, id, policies, hook } = effect
  const { cut } = effect
  if (!cut && leases.timers.get(slot)?.expired()) {
    leases.retireTimer(slot)
    return { kind: "toolDeadline", id, unheard: true }
  }
  const { context, startedAt, reviewResult, metadata } = leases.capability(effect.args)
  leases.forget(slot)
  let result = effect.result
  if (!cut && reviewResult !== undefined) result = reviewResult
  else if (metadata !== undefined) result = { ...result, meta: metadata }
  const failure = (error: unknown): Reviewed => ({ review: { ...run.fault(error), kind: "throw" } })
  function invoke() {
    const { signal, toolName } = context
    if (cut && !signal.aborted) leases.scope()?.controller.abort(run.errors.at(-1))
    const task = reviewEffects(policies, result, context, run.direct?.policies ?? [], run.fault,
      hook, run.resultWave, startedAt)
    if (!cut) return task
    return settlesWithin(Promise.resolve(task), run.teardown()).then(settled =>
      settled ? task : failure(stageTeardown(run.teardown(), toolName, "finalization", signal.reason)))
  }
  const accept = (reply: Reviewed): Completion => ({ kind: "toolAfter", id, ...reply })
  return toolWave(run, effect, invoke, accept, error => accept(failure(error)))
}
