import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentInvocationOptions } from "../../agent/define/session-contract.ts"
import type { AgentCompactionConfig } from "../../agent/memory/compaction-config.ts"
import type { CompactionTrigger } from "../../agent/loop/event-types.ts"
import type { ModelRegistry } from "../../runtime/registry.ts"
import type { CompactionPort } from "./run-ports.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import type { Prepared } from "./session-prepare.ts"
import { modelCompactionBudget } from "../../agent/memory/compaction-budget.ts"
import { runTraceId } from "./run-entropy.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runStamp } from "./run-model-io.ts"
import { resumeSummary, type Action } from "./run-summary.ts"

type Maintain = NonNullable<RunCapabilities["maintain"]>
type Info = Awaited<ReturnType<ModelRegistry["resolveModelInfo"]>>
type Budget = ReturnType<typeof modelCompactionBudget>
type Metadata<T> = { key: string; value: T }
interface Memo { info?: Metadata<Info>; budget?: Metadata<Budget> }
interface Delivery {
  trigger: CompactionTrigger
  tools: readonly unknown[]
  additionalInstructions?: string | undefined
  effects?: Parameters<Maintain>[1] | undefined
  lifecycle?: unknown
  summaryReport?: unknown
}

interface Host {
  owner: AgentSession
  engine: CompactionPort
  memo: Memo
  invocation: AgentInvocationOptions
  parent: AbortSignal
  delivery: Delivery
  policy: AgentCompactionConfig
}

export interface SummaryRoute {
  window: { size: number; readBytes: number; readChunks: number }
  collect: boolean
  collectCleanup: boolean
  teardown: [string, string]
  reasoningEffort?: Config["reasoningEffort"]
  id: string
  provider: string
  model: string
  refresh: boolean
  skip: boolean
  remember: boolean
}

export interface PressureRun extends Host {
  registry: ModelRegistry
  lifetime: AbortController
  scope: ReturnType<typeof runAbortScope>
  signal: AbortSignal
  timeout: ReturnType<typeof setTimeout> | undefined
  seed: ReturnType<typeof runTraceId>
  key: { observer: boolean; scope: boolean; hooks: boolean }
  effects: Delivery["effects"]
  teardown: AgentCompactionConfig["teardownTimeoutMs"]
}

type Run = PressureRun
type Model = Pick<SummaryRoute, "provider" | "model">
type Config = ReturnType<AgentSession["callConfig"]>

export function pressureCallback(drive: Prepared): Maintain {
  return (trigger, effects, schemas) => {
    const { state, owner, invocation, compaction, scope, stream, instructions, runId } = drive
    const session = state as typeof state & { compactionModels?: Memo }
    const delivery = { trigger, effects, lifecycle: state.lifecycle, runId, notify: stream?.notify,
      additionalInstructions: instructions, tools: schemas === undefined ? drive.schemas : schemas }
    return runCompaction({ owner, engine: state.engine, invocation, policy: compaction as AgentCompactionConfig,
      memo: session.compactionModels ??= {}, parent: scope!.signal, delivery })
  }
}

function open(host: Host): PressureRun {
  const policy = { ...host.policy }
  const registry = host.owner.options.registry
  const lifetime = new AbortController()
  const scope = runAbortScope(lifetime, host.parent)
  const teardown = policy.teardownTimeoutMs
  const timeout = policy.summaryTimeoutMs === undefined ? undefined : setTimeout(() => {
    lifetime.abort(new DOMException("The operation was aborted due to timeout", "TimeoutError"))
  }, policy.summaryTimeoutMs)
  const seed = runTraceId()
  const { effects, lifecycle } = host.delivery
  const key = { observer: Boolean(effects?.observer), scope: Boolean(effects), hooks: lifecycle !== undefined }
  return { ...host, policy, registry, lifetime, scope, signal: scope.signal, timeout, seed, key, effects, teardown }
}

async function metadata(run: Run, { provider, model }: Model, refresh: boolean) {
  const key = [provider, model].join("\0")
  const { memo } = run
  if (!refresh && memo.info?.key === key) return memo.info.value
  const value = await run.registry.resolveModelInfo(provider, model, run.signal)
  memo.info = { key, value }
  return value
}

async function budget(run: Run, config: Config) {
  const key = [config.provider, config.model, config.maxTokens].join("\0")
  const known = run.memo.budget
  if (known?.key === key) return known
  let info: Info
  try { info = await metadata(run, config, false) }
  catch { return { key } }
  const value = modelCompactionBudget(config, info)
  return run.memo.budget = { key, value }
}

function route(run: Run, { provider, model }: Config, missing: boolean): SummaryRoute {
  const { engine, key, policy, delivery, effects, teardown, seed } = run
  const { summarizationProvider, summarizationModel, summarizationEffort } = policy
  const routing = { provider, model, trigger: delivery.trigger, summarizationProvider, summarizationModel,
    summarizationEffort, teardown: String(teardown), report: delivery.summaryReport !== undefined,
    bytes: policy.maxSummaryResponseBytes, chunks: policy.maxSummaryStreamEvents,
    observed: effects?.observer !== undefined, missing, limited: policy.maxInputTokens !== undefined }
  const value = { id: seed, stamp: runStamp(), routing }
  return (JSON.parse(engine.commitCompaction(JSON.stringify({ key, value }))) as { value: SummaryRoute }).value
}

async function summaryModel(run: Run, route: SummaryRoute) {
  let info: Info | undefined
  let missing: { reason: unknown } | undefined
  try { info = await metadata(run, route, route.refresh) }
  catch (reason) { missing = { reason } }
  const contextWindow = info?.context?.contextWindow
  const output = info?.maxOutputTokens
  // The lookup failure takes precedence over a concurrent abort, once a summary is selected.
  try { run.signal.throwIfAborted() }
  catch (reason) { missing ??= { reason } }
  return { missing, output, contextWindow }
}

async function select(run: Run) {
  const { owner, invocation, delivery, engine, key, policy } = run
  const config = owner.callConfig(invocation)
  const receipt = await budget(run, config)
  run.signal.throwIfAborted()
  const plan = route(run, config, !("value" in receipt))
  if (plan.skip) return null
  if (plan.remember) run.memo.budget = { key: receipt.key, value: null }
  const { missing, output, contextWindow } = await summaryModel(run, plan)
  const system = owner.systemInstructions(delivery.additionalInstructions)
  const native = owner.definition.nativeTools
  const tools = native.length ? [...delivery.tools, ...native] : delivery.tools
  const { provider, model, id } = plan
  const head = { id, provider, model, system, tools, trigger: delivery.trigger, stamp: runStamp() }
  const limits = { budget: "value" in receipt ? receipt.value : null, output, contextWindow }
  const packet = JSON.stringify({ key, value: [head, policy, limits] })
  const selection = JSON.parse(engine.selectCompaction(packet)) as Action
  if (selection.op === "finish") return null
  return resumeSummary({ ...run, id, selection, route: plan, tools, missing })
}

/** One linked timer covers both model lookups and the selected summary. */
export async function runCompaction(host: Host) {
  if (!host.engine.canCompact()) return null
  const run = open(host)
  try { return await select(run) }
  finally {
    clearTimeout(run.timeout)
    run.scope.dispose()
  }
}
