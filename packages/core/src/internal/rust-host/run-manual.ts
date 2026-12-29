import type { JsonObject } from "../../primitives/json.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { safeErrorRecord, type CorrelationContext } from "../../observation/index.ts"
import type { ModelInvocationContext } from "../../observation/report.ts"
import type { RuntimeSessionConfiguration, RuntimeCompactionOutcome } from "./agent-session-runtime-binding.ts"
import { observationReceipts, observationScope, observationStart, runObservationEffects,
  type ProviderScope } from "./run-observation-effects.ts"
import { runTraceId, runSpanId } from "./run-entropy.ts"
import { runStamp } from "./run-model-io.ts"
import { runCompaction } from "./run-pressure.ts"
import { hostError } from "./session-bindings.ts"

type Pressure = Parameters<typeof runCompaction>[0]
type Delivery = Pressure["delivery"]
type Input = Omit<Pressure, "delivery" | "policy"> & {
  policy: Pressure["policy"] | false
  lifecycle?: unknown
  tools: readonly unknown[]
  configuration?: RuntimeSessionConfiguration
  refused?: { error: unknown }
}

type Observer = ReturnType<typeof runObservationEffects>
type Reply = {
  root?: CorrelationContext
  observe?: Parameters<Observer["dispatch"]>[0]
  forget: Parameters<Observer["forgetSpan"]>[0][]
  warnings?: JsonObject[]
  report: RuntimeCompactionOutcome["report"]
  failure?: Parameters<typeof hostError>[0]
}
type Setting = { owner: "agent-run" | "model-call"; trigger: Delivery["trigger"] }
type Manual = ReturnType<typeof begin>

function begin(input: Input) {
  const { owner, configuration } = input
  const id = runTraceId()
  const traceId = owner.options.trace?.traceId ?? runTraceId()
  const started = runStamp()
  const observation = owner.options.observation
  let boundary
  if (observation !== undefined) boundary = "requiredBoundary" in observation
    ? { requiredBoundary: observation.requiredBoundary } : { defaultMode: observation.mode }
  const root: CorrelationContext = { runId: id, traceId, spanId: runSpanId(),
    parentSpanId: owner.options.trace?.parentSpanId ?? null,
    sessionId: owner.conversationId, conversationId: owner.conversationId }
  const observer = configuration && observation ? runObservationEffects(observation) : undefined
  const logger: ModelInvocationContext["logger"] = undefined
  return { ...input, id, root, started, observation, boundary, observer,
    logger: logger as ModelInvocationContext["logger"], modelReport: undefined as unknown }
}

function commit<T>({ engine, id }: Manual, stamp: ReturnType<typeof runStamp>, fields: object) {
  const packet = JSON.stringify({ key: {}, value: { id, stamp, ...fields } })
  return (JSON.parse(engine.commitCompaction(packet)) as { value: T }).value
}

async function tell(run: Manual, fields: object) {
  for (;;) {
    const reply = commit<Reply>(run, runStamp(), fields)
    if (reply.observe === undefined) {
      for (const warning of reply.warnings ?? []) run.logger?.warn("Lifecycle hook failed", warning)
      return reply
    }
    for (const span of reply.forget) run.observer!.forgetSpan(span)
    const replies = await run.observer!.dispatch(reply.observe)
    fields = { manual: { hear: observationReceipts(replies) } }
  }
}

function errorInfo(run: Manual, reason: unknown) {
  return run.observer === undefined ? {} : { error: safeErrorRecord(reason) }
}

async function open(run: Manual) {
  const { root, observation, owner, refused, parent, configuration } = run
  const start = run.observer === undefined ? undefined : observationStart(
    observation!, owner.options.observationResource, owner.definition.id, owner.conversationId)
  const skills = refused === undefined ? undefined : { aborted: parent.aborted, ...errorInfo(run, refused.error) }
  const open = { traceId: root.traceId, observation: start, skills }
  const reply = await tell(run, { manual: { open } })
  run.root = reply.root ?? root
  run.logger = configuration!.logger?.(run.root)
}

function context(run: Manual, enabled: Setting): ModelInvocationContext | undefined {
  if (run.configuration === undefined) return
  const { owner, root, logger } = run
  return {
    agentId: owner.definition.id,
    ...owner.options.observation !== undefined && { observation: owner.options.observation },
    ...owner.options.observationResource !== undefined && { resource: owner.options.observationResource },
    ...owner.definition.providerOptions !== undefined && { providerOptions: owner.definition.providerOptions },
    correlation: root, ...logger !== undefined && { logger }, terminalCheckpointOwner: enabled.owner,
  }
}

function effects(observer: Observer, context: ModelInvocationContext): NonNullable<Delivery["effects"]> {
  let active: { scope: ProviderScope; held: ReturnType<typeof observationScope> } | undefined
  return {
    observer,
    openScope(scope) {
      active = { scope, held: observationScope(scope.lease.nextSequence, scope.monotonicOrigin) }
    },
    finishScope() {
      if (!active) return
      const { scope, held } = active
      active = undefined
      return { id: scope.lease.id, nextSequence: held.close() }
    },
    context() {
      if (!active) return context
      return { ...context, correlation: active.scope.correlation, scope: active.held.scope }
    },
  }
}

function invoke(run: Manual) {
  if (run.refused !== undefined) throw run.refused.error
  run.parent.throwIfAborted()
  const setting = run.policy === false ? false : { ...run.policy }
  const enabled = commit<Setting | null>(run, run.started, { setting })
  if (!enabled) return null
  const scope = context(run, enabled)
  const delivery = { trigger: enabled.trigger, tools: run.tools, lifecycle: run.lifecycle,
    summaryReport(report: unknown) { run.modelReport = report },
    ...run.configuration !== undefined && { runId: run.id, hear: () => tell(run, { manual: { hear: null } }) },
    ...run.observer !== undefined && { effects: effects(run.observer, scope!) }, context: scope }
  return runCompaction({ ...run, policy: setting as Pressure["policy"], delivery })
}

export async function manualCompaction(input: Input): Promise<RuntimeCompactionOutcome> {
  const run = begin(input)
  if (run.configuration !== undefined) await open(run)
  let result: RuntimeCompactionOutcome["result"] = null
  let failure: unknown
  let caught
  try {
    const pending = invoke(run)
    if (pending !== null) result = await pending as RuntimeCompactionOutcome["result"]
  } catch (error) {
    failure = error
    caught = { empty: error == null, ...errorInfo(run, error) }
  }
  const aborted = run.parent.aborted
  const code = requireRustRuntime().coreJsGlue("diagnosticError", ["code", failure, diagnosticErrorCode])
  const observation = run.observation === undefined ? undefined : { mode: run.observation.mode, ...run.boundary }
  const terminal = { traceId: run.root.traceId, started: run.started, aborted, caught, code, observation }
  const packet = await tell(run, { modelReport: run.modelReport, terminal })
  if (packet.failure) failure = hostError(packet.failure)
  return Object.freeze({ result, report: packet.report, failure })
}
