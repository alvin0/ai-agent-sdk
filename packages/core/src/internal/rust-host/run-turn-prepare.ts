import { questionTool } from "./run-user-input-effect.ts"
import { imagePlaceholderHandle, resolveImageRetention } from "../../agent/history/image-retention.ts"
import type { RunTurnOptions } from "../../agent/loop/turn/types.ts"
import type { RunAgentOptions } from "../../agent/mode/run-agent.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { turnRequest, toolSchema, turnTrace } from "./run-request.ts"
import { contextRegistrations } from "./run-context-section.ts"
import { turnHooks } from "./run-hook-facts.ts"
import { toolPolicyRegistrations, toolRegistrations } from "./run-registrations.ts"
import { hookTiming } from "./run-hook-timing.ts"
import { runSpanId, runTraceId, turnIdentity } from "./run-entropy.ts"
import { workStamp } from "./run-work-clock.ts"
import { flow } from "./run-engine-session.ts"
import { clarificationSchema, selfCheckSchema } from "./run-engine-schema.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { turnTools } from "./run-turn-catalog.ts"
import { programGenerations } from "./run-program-host.ts"
import { turnAccounting } from "./run-turn-accounting.ts"
import type { Turn } from "./run-turn-port.ts"
import type { SessionStart } from "./run-commands.ts"
import type { RunCapabilities } from "./run-capabilities.ts"

export type Options = RunTurnOptions & Pick<RunAgentOptions, "lifecycleHooks"> & {
  userInput?: RunCapabilities["userInput"] }
export type Pinned = Map<string, ToolDefinition> | undefined
export interface Plan {
  attachedEvents?: import("../../agent/hooks/types.ts").HookEventName[]
  mode: string
  programs?: SessionStart["programs"]
  ask: boolean
  structured: boolean
  system?: string
  forcedSystem?: string
  instructions?: string
  execution: {
    config: object
    invalid: string
    inline: boolean
    selfCheck: boolean
    interactive: boolean
    measure: boolean
    report: boolean
    exact: boolean
    requestBytes?: number
  }
}
export type Catalog = {
  capture: true | undefined
  limit: SessionStart["requestLimit"]
  captureRequestCatalog: RunCapabilities["captureRequestCatalog"]
  source: NonNullable<RunCapabilities["programHost"]>["source"]
  plainSource: NonNullable<RunCapabilities["programHost"]>["plainSource"]
  delivery: { stopped: string; surface?: "agent-inline"; boundary: "text-delta"
    opening?: { until: "text-delta"; turns: number; initial?: number } }
}

function request(options: Options, plan: Plan, tools: ToolDefinition[], signal: AbortSignal) {
  const schemas = tools.map(toolSchema)
  if (plan.execution.selfCheck) schemas.push(selfCheckSchema())
  if (plan.ask) schemas.push(clarificationSchema(plan.execution.interactive))
  const all = options.nativeTools == null ? schemas.slice() : [...schemas, ...options.nativeTools]
  const request = turnRequest(options, plan.system, all.length ? all : undefined, signal)
  return { request, schemas, all }
}

function name(value: unknown) {
  return typeof value === "string" ? value : ""
}

export function prepare(options: Options, plan: Plan, pinned: Pinned, signal: AbortSignal) {
  const catalog = pinned ? Array.from(pinned.values()) : []
  const tools = plan.execution.inline && options.spillStore
    ? flow<ToolDefinition[]>("spillReader", catalog, options.spillStore) : catalog
  const facts = request(options, plan, tools, signal)
  const { provider, model, inputModalities } = options.config
  const config = Object.assign(plan.execution.config, {
    provider: name(provider), model: name(model), projectInputs: inputModalities != null,
  })
  return { ...facts, tools, config, pinned, catalog }
}

export type Prepared = ReturnType<typeof prepare>

export function configure(turn: Turn, plan: Plan, { tools, config }: Prepared, snapshot: boolean) {
  const { options, lifecycle } = turn
  const finalize = options.finalize
  const finalizeTools = finalize != null && !plan.execution.inline ? Array.from(finalize.tools ?? []) : undefined
  const registered = toolRegistrations(tools)
  const contextSections = contextRegistrations(options.contextSections)
  const { hooks, lifecycleHooks } = options as Options
  const hooked = hooks !== undefined || options.contextSections !== undefined || lifecycleHooks !== undefined
  Object.assign(config, { mode: plan.mode, finalizeTools, tools: registered, contextSections,
    hookTiming: hooked ? hookTiming(options) : undefined,
    hooks: turnHooks(options, snapshot), toolPolicy: toolPolicyRegistrations(options.interceptors),
    lifecycle: lifecycle?.metadata })
}

export function resolveImages(options: Options) {
  return resolveImageRetention(options.imageRetention)
}

export function bindImages(config: object, images: ReturnType<typeof resolveImages>) {
  if (images !== undefined) Object.assign(config,
    { images: effectReceipt("sessionImages", images, imagePlaceholderHandle()) })
}

function suppliedIds({ accounting, trace }: Options) {
  return accounting === undefined && trace === undefined ? turnIdentity() : {
    spanId: runSpanId(), runId: accounting?.runId ?? runTraceId(), traceId: trace?.traceId ?? runTraceId(),
    firstModel: undefined,
  }
}

function identity(options: Options) {
  const { accounting, trace } = options
  const ids = suppliedIds(options)
  return { ...ids, reportTraceId: accounting?.modelInvocation?.correlation?.traceId ?? ids.traceId,
    conversationId: trace?.conversationId ?? ids.runId, agentId: trace?.agentId ?? "agent" }
}

function priorUsage(options: Options) {
  const stop = options.accounting?.usageStop
  return stop && { usageRequired: !!stop.usageRequired, usageUnavailable: !!stop.usageUnavailable,
    modelCallId: stop.report.modelCallId }
}

function command(options: Options, plan: Plan, ids: ReturnType<typeof identity>, catalog: Catalog,
  prepared: Prepared, turn: Turn) {
  const { runId, traceId, reportTraceId, spanId, conversationId } = ids
  const { programs, system, forcedSystem, instructions } = plan
  const { capture, limit, delivery } = catalog
  const traceDetails = turnTrace(options, system, forcedSystem, prepared.schemas, delivery.surface,
    ids.agentId)
  const usageStop = priorUsage(options)
  return { runId, traceId, reportTraceId, spanId, usageStop, stamp: workStamp(plan.execution.measure),
    ownedSignal: options.signal === undefined || undefined, captureRequestCatalog: capture,
    programs, resolveProgramContexts: programs !== undefined || undefined,
    lifecycle: turn.lifecycle === undefined ? undefined : {
      conversationId, instructions, transferred: turn.lifecycle.transferred(),
    },
    structuredOutput: plan.structured || undefined, requestLimit: limit,
    toolsDisabled: options.toolChoice === "none" || undefined, nativeTools: !!options.nativeTools?.length || undefined,
    validateOutput: options.validateOutput !== undefined || undefined, traceDetails } as SessionStart
}

function reporting(options: Options, turn: Turn) {
  const { logger, accounting } = options
  if (accounting !== undefined) {
    const record = accounting.recordModelCall
    if (typeof accounting.startOperation !== "function") {
      throw new TypeError("this.options.accounting?.startOperation is not a function")
    }
    turn.ledger = turnAccounting(accounting, options.config.model, record)
  }
  return { runId: accounting?.runId, approvalLedger: accounting,
    logger: logger === undefined ? undefined : () => logger,
    modelTeardownMs: options.teardownTimeoutMs, toolTeardownMs: options.bounds?.toolTeardownTimeoutMs }
}

function slots(options: Options, turn: Turn, plan: Plan, ids: ReturnType<typeof identity>, catalog: Catalog) {
  const accounting = reporting(options, turn)
  const userInput = plan.ask ? options.userInput : undefined
  const { source, plainSource, captureRequestCatalog, delivery } = catalog
  const { measure, interactive, exact, report } = plan.execution
  const programHost = plan.programs === undefined ? undefined : {
    question: questionTool(interactive, userInput), binding: turn.engine,
    generation: programGenerations(), source, plainSource,
  }
  const { trace, interceptors, approvals, spillStore, contextSections, validateOutput, finalize } = options
  const { toolErrorRendering } = options
  return { traceId: ids.traceId, agentId: ids.agentId, ...accounting,
    conversationId: trace?.conversationId, parentSpanId: ids.spanId, inlineStream: turn.inline,
    forcedSystem: plan.forcedSystem, hasNativeTools: !!options.nativeTools?.length,
    userInput, programHost, captureRequestCatalog,
    lifecycle: turn.lifecycle, lifecycleIdentity: turn.lifecycle && turn.identity,
    policies: interceptors, approvals, spillStore, contextSections, validateOutput, finalize, workTime: measure,
    contextScope: { agentId: trace?.agentId, conversationId: trace?.conversationId },
    renderToolError: typeof toolErrorRendering === "function" ? toolErrorRendering : undefined,
    publishEvents: true, firstBoundary: delivery.opening ?? delivery.boundary, exactStreamLimit: exact,
    requiresReport: report } as RunCapabilities
}

export function connect(turn: Turn, options: Options, plan: Plan, prepared: Prepared) {
  const ids = identity(options)
  const host = turnTools(options.tools, plan, prepared)
  turn.command = command(options, plan, ids, host, prepared, turn)
  turn.stopped = host.delivery.stopped
  turn.opening = host.delivery.opening!
  return { slots: slots(options, turn, plan, ids, host), first: ids.firstModel }
}
