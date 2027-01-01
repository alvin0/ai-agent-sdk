import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelInvocationContext } from "../../observation/report.ts"
import type { CompactionResult } from "../../agent/memory/compaction.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import { runStamp } from "./run-model-io.ts"
import { observationReceipts, type ObservationAction, type ProviderScope } from "./run-observation-effects.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
import type { PressureRun, SummaryRoute } from "./run-pressure.ts"
import { raceWithSignal } from "../../agent/loop/tool-call-host.ts"
import { ModelError } from "../../errors/model-error.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import { waitForSettlement } from "../../async/index.ts"
import { runModelCursor } from "./run-model-cursor.ts"
import { requestTool } from "./run-engine-model.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { estimateUsage } from "./run-usage-estimator.ts"
import { freezePacket } from "./freeze-packet.ts"
import { retainSummaryReplay } from "./encoded-run-history.ts"

type Wave = Parameters<typeof performLifecycleWave>
type Delivery = PressureRun["delivery"] & {
  context?: ModelInvocationContext
  runId?: string
  hear?(): Promise<unknown>
  notify?(events: unknown): void
  settled?(): Promise<void>
  summaryReport?(value: unknown): void
  lifecycle?: { callbacks: Wave[0]; signal: AbortSignal; completeBackground: Wave[1]["completeBackground"] }
}

interface Dispatch {
  next: "before" | "stop" | "prepare" | "return" | "overflow" | "close" | "reject" | "complete"
  forget?: number[]
  error?: string
  hookError?: string
  notify: boolean
  report: boolean
  open: boolean
  estimator?: string
}

interface Failure { message: string; code: string; typeError?: true }

interface Packet {
  events: unknown
  modelReport: unknown
  providerScope: ProviderScope
  maintenanceObservation: ObservationAction[]
  hook?: { wave: Wave[1]["wave"]; trigger: string; turn?: number; step?: number }
  stop: string
  checkpoint: CompactionResult
  failure: Failure
  includeTools: boolean
  maxTokens: number
  request: Partial<GenerateOptions>
  messages: GenerateOptions["messages"]
  toolChoice: NonNullable<GenerateOptions["toolChoice"]>
}

export type Action =
  | { op: "finish"; value: Failure & { stop: string } }
  | { op: "emit" | "call"; key: string; args: [Packet, Dispatch] }
interface Input extends PressureRun {
  id: string
  route: SummaryRoute
  selection: Action
  tools: readonly unknown[]
}

interface Summary extends Input {
  delivery: Delivery
  selected: boolean
  report?: unknown
  stream?: SummaryStream
}

function commit<T = Action>(run: Summary, fields: object): T {
  const packet = { key: run.key, value: { id: run.id, stamp: runStamp(), ...fields } }
  return JSON.parse(run.engine.commitCompaction(JSON.stringify(packet))) as T
}

function notify(run: Summary, packet: Packet, dispatch: Dispatch) {
  if (dispatch.notify) run.delivery.notify?.(packet.events)
}

function publish(run: Summary, packet: Packet, dispatch: Dispatch) {
  if (dispatch.report) run.delivery.summaryReport?.(packet.modelReport)
  notify(run, packet, dispatch)
}

function open(run: Summary, packet: Packet, dispatch: Dispatch) {
  for (const span of dispatch.forget ?? []) run.effects!.observer!.forgetSpan(span)
  if (dispatch.error) throw new Error(dispatch.error)
  if (dispatch.open) run.effects!.openScope(packet.providerScope)
}

async function effect(run: Summary, action: Exclude<Action, { op: "finish" }>, stream?: SummaryStream) {
  const [packet, dispatch] = action.args
  if (action.key === "observe") {
    const replies = run.effects!.observer!.dispatch(packet.maintenanceObservation)
    return commit(run, { observations: observationReceipts(replies instanceof Promise ? await replies : replies) })
  }
  if (!stream) throw new Error("Missing summary stream")
  if (action.key !== "pull") {
    return stream.estimate(packet as unknown as Parameters<typeof estimateUsage>[1], dispatch.estimator)
  }
  if (packet) publish(run, packet, dispatch)
  return stream.pull()
}

async function receive(run: Summary, action: Action, stream?: SummaryStream) {
  while (action.op !== "finish") {
    const [packet, dispatch] = action.args
    open(run, packet, dispatch)
    if (action.op === "emit") {
      if (action.key === "publish") publish(run, packet, dispatch)
      return { packet, dispatch, published: action.key === "publish" }
    }
    action = await effect(run, action, stream)
  }
  throw new Error("Missing compaction dispatch")
}

type Received = Awaited<ReturnType<typeof receive>>

async function hook(run: Summary, { packet, dispatch }: Received, summary?: string) {
  const { wave, trigger, turn, step } = packet.hook!
  if (dispatch.hookError) throw new Error(dispatch.hookError)
  const { callbacks, signal, completeBackground } = run.delivery.lifecycle!
  const { runId } = run.delivery
  const payload = { trigger, conversationId: run.owner.conversationId, ...runId !== undefined && { runId },
    ...turn !== undefined && { turn }, ...step !== undefined && { step }, ...summary !== undefined && { summary } }
  const reply = await performLifecycleWave(callbacks, {
    wave, payload: payload as Wave[1]["payload"], foreground: run.signal, background: signal, completeBackground,
    retain() { throw new Error("Unexpected compaction hook replacement") },
  })
  return commit(run, { hook: reply, aborted: run.signal.aborted })
}

async function checkpoint(run: Summary, result: Received) {
  const { checkpoint, hook: wave } = result.packet
  if (wave !== undefined) {
    const reply = await hook(run, result, checkpoint.summary)
    const hear = run.delivery.hear
    if (hear) await hear()
    if (reply.op === "finish" && reply.value !== null) throw new LifecycleHookStop(reply.value.stop)
    if (run.delivery.runId !== undefined) run.parent.throwIfAborted()
  }
  return deepFreeze(checkpoint)
}

type Prepared = Awaited<ReturnType<Summary["registry"]["prepareCall"]>>
type Stream = ReturnType<Prepared["stream"]>
type Estimate = Parameters<typeof estimateUsage>[1]

class SummaryStream {
  readonly iterator
  readonly cursor
  finished = false

  constructor(readonly run: Summary, readonly request: GenerateOptions, readonly handle: Stream) {
    this.iterator = handle[Symbol.asyncIterator]()
    this.cursor = runModelCursor(this.iterator)
  }

  record(report: unknown) {
    this.run.report = report
    if (report !== undefined) this.run.delivery.summaryReport?.(report)
  }

  async pull() {
    const { signal, route, effects } = this.run
    const batch = await applyEffects(signal, [route.window],
      limit => this.cursor.pull(limit, false, () => {}), values => values?.[0])
    signal.throwIfAborted()
    if (!batch) throw new Error("Missing compaction model receipt")
    if (route.collect && batch.eof) this.record(await this.handle.report)
    if (batch.error !== undefined) throw batch.error.reason
    const { chunks, eof } = batch
    this.finished = eof
    const providerSequence = eof ? effects?.finishScope() : undefined
    return commit(this.run, { batch: [{ kind: "model", id: 0, chunks, eof }],
      modelReport: this.run.report, providerSequence })
  }

  async estimate(packet: Estimate, message?: string) {
    const estimator = this.run.owner.options.usagePolicy?.estimator
    if (estimator === undefined) throw new Error(message)
    // Closing a failed cursor aborts its private lifetime. Its bill still belongs to the parent.
    const request = this.finished ? this.request : { ...this.request, signal: this.run.parent }
    const estimatedUsage = await estimateUsage(estimator, packet, request, this.run.parent)
    return commit(this.run, { estimatedUsage })
  }

  async cleanup() {
    const { route, signal, lifetime, teardown } = this.run
    lifetime.abort(new Error("Compaction stopped"))
    this.cursor.close(signal.reason)
    const iterator = this.iterator
    const cleanup = iterator.return?.()
    const settled = cleanup === undefined || await waitForSettlement(cleanup, teardown)
    if (route.collectCleanup) {
      if (settled) this.record(await this.handle.report)
      else this.record(snapshotUnsettledModelCall(iterator))
    }
    if (!settled) {
      const [message, code] = route.teardown
      throw Object.assign(new Error(message), { code })
    }
  }

  async complete(start: Action) {
    const result = await receive(this.run, start, this)
    const { next } = result.dispatch
    if (next === "overflow") return null
    this.run.selected = next === "close"
    if (next === "complete") return await checkpoint(this.run, result)
    if (next === "reject" || next === "close") {
      const { message, code, typeError } = result.packet.failure
      if (typeError) throw new TypeError(message)
      throw Object.assign(new Error(message), code === undefined ? {} : { code })
    }
    return null
  }
}

async function summaryLimit(run: Summary, requested: number) {
  const { registry, signal, route } = run
  const pending = registry.resolveModelInfo(route.provider, route.model, signal)
  const info = await raceWithSignal(pending, signal)
  const summaryModel = { requested, output: info.maxOutputTokens, context: info.context?.contextWindow }
  return commit<{ value: number }>(run, { summaryModel }).value
}

async function openSummary(run: Summary, packet: Packet) {
  const { route, registry, signal } = run
  const context = run.effects?.context() ?? run.delivery.context
  const { provider, model, reasoningEffort } = route
  const maxTokens = await summaryLimit(run, packet.maxTokens)
  const call = { provider, model, ...reasoningEffort !== undefined && { reasoningEffort }, maxTokens }
  const prepared = await raceWithSignal(registry.prepareCall(call, signal, context), signal)
  // Let preparation settle before dispatch. Otherwise cancellation in the first summary read can
  // expose the caller reason instead of the aborted model stream (upgrade-ends).
  await Promise.resolve()
  const options = { ...packet.request }
  if (packet.includeTools) {
    const tools = run.tools as NonNullable<GenerateOptions["tools"]>
    Object.assign(options, { tools: tools.map(requestTool) })
  }
  Object.assign(options, { toolChoice: packet.toolChoice })
  const envelope = (messages: GenerateOptions["messages"]) => ({ ...prepared.config, messages, ...options })
  const start = commit(run, { prepared: { envelope: envelope([]) } })
  if (start.op === "finish") throw new ModelError(start.value.message, start.value.code)
  const messages = freezePacket(packet.messages)
  const request = { ...envelope(messages), signal }
  retainSummaryReplay(request, messages)
  const stream = new SummaryStream(run, request, prepared.stream(request, context))
  run.stream = stream
  try { return await stream.complete(start) }
  finally { if (!stream.finished) await stream.cleanup() }
}

async function request(run: Summary) {
  let result = await receive(run, run.selection)
  if (result.dispatch.next === "before") {
    const action = await hook(run, result)
    const hear = run.delivery.hear
    if (action.op === "finish") {
      if (hear) await hear()
      run.signal.throwIfAborted()
      return null
    }
    result = await receive(run, action)
    if (hear) await hear()
  }
  const { packet, dispatch } = result
  if (dispatch.next === "stop") throw new LifecycleHookStop(packet.stop)
  run.selected = true
  notify(run, packet, dispatch)
  // Deliver the opening event to a waiting reader before starting the model.
  // As for a normal publication, a pending callback does not block the producer.
  if (dispatch.notify) await run.delivery.settled?.()
  if (dispatch.next === "return") return null
  return openSummary(run, packet)
}

function late(run: Summary, reason: unknown) {
  const name = run.lifetime.signal.reason?.name
  const code = (reason as { code?: unknown } | null)?.code
  const late = { name: typeof name === "string" ? name : null, code: typeof code === "string" ? code : null,
    parent: run.parent.aborted, limit: String(run.policy.summaryTimeoutMs) }
  const reply = commit(run, { late })
  if (reply.op !== "finish" || !reply.value) return reason
  const error = new Error(reply.value.message, reason === undefined ? undefined : { cause: reason })
  return Object.assign(error, { code: reply.value.code })
}

export async function resumeSummary(input: Input) {
  const run: Summary = { ...input, delivery: input.delivery as Delivery, selected: false }
  try { return await request(run) }
  catch (error) {
    if (!run.selected) throw error
    const reason = late(run, error)
    const providerSequence = run.effects?.finishScope()
    const aborted = run.signal.aborted
    const failure = reason instanceof Error ? reason.message : String(reason)
    const action = commit(run, { modelReport: run.report, providerSequence, aborted, failure })
    const { packet, dispatch, published } = await receive(run, action, run.stream)
    if (!published) notify(run, packet, dispatch)
    throw reason
  }
}
