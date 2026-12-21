import { performWire, type WireAction } from "./host-executor.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { launchFactory } from "./run-worker-factory.ts"
import { captureLimit, constructingWorkers } from "./session-bindings.ts"
import { agentPolicy } from "./agent-policy.ts"
import { cloneAgent, type AgentDefinition, type DefinedAgent } from "../../agent/define/definition.ts"
import { AgentSession, type AgentSessionOptions } from "../../agent/define/session.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { workerSetupScope } from "./run-team-scopes.ts"
import { runStamp } from "./run-engine-effects.ts"
import { captureWorkerSession, inheritedWorkerTools } from "./run-engine-session.ts"

export interface WorkerSetupEngine {
  beginWorkerSetup(member: number, stamp: ReturnType<typeof runStamp>, source: WorkerSetupRequest["select"]["key"], lead: string, worker?: string): Promise<WorkerSetupRequest>
  finishWorkerSetup(receipt: SetupCompletion): Promise<WorkerSetupResult>
}

import type { WorkerSetupRequest, SetupCompletion, WorkerSetupResult, WorkerSetupReceipt, WorkerGuards } from "./run-team-wire.ts"
export type { WorkerSetupRequest, SetupCompletion, ToolScope, WorkerSetupResult } from "./run-team-wire.ts"

type WorkerCapabilities = {
  agent: AgentSession
  catalog: Pick<ReturnType<typeof captureWorkerSession>, "lifecycle" | "tools">
}

export type ConfiguredWorker = WorkerCapabilities & Extract<WorkerSetupResult, { kind: "ready" }>

type Hooks = ManagedAgentTeamOptions["lifecycleHooks"]
type HookSource = Exclude<NonNullable<Hooks>, readonly unknown[]>
function hookSources(hooks: Hooks) {
  const { hookShapes, emptyHooks } = queueBindings()
  const shape = hookShapes[hooks == null ? "nullish" : Array.isArray(hooks) ? "array" : "scalar"]
  return { empty: emptyHooks, single: [hooks as HookSource], many: hooks as readonly HookSource[] }[shape]
}

type HookLayers = import("./run-team-admission.ts").ManagedBinding["hooks"]
export function memberHooks(order: HookLayers, common: Hooks, local: Hooks) {
  if (order === null) return queueBindings().absentHooks
  const handles = { common, local }
  return { lifecycleHooks: order.flatMap(key => hookSources(handles[key])) }
}

type Team = ManagedAgentTeamOptions
function leadGuards(lead: NonNullable<Team["leadSessionOptions"]>) {
  const sources = hookSources(lead.lifecycleHooks).map(source => ({
    source, facts: Object.entries(source).map(([name, rows]) =>
      [name, Array.isArray(rows) ? rows.map(row => captureLimit(row.async)) : null]),
  }))
  return { sources, interceptors: lead.interceptors, approvals: lead.approvals }
}

export function workerGuards(lead: NonNullable<Team["leadSessionOptions"]>, common: Hooks) {
  return (worker: Team["workerSessionOptions"]) => {
    const shared = new Set([...hookSources(common), ...hookSources(worker?.lifecycleHooks)])
    const { sources, interceptors, approvals } = leadGuards(lead)
    return agentPolicy<WorkerGuards>("teamPortWorkerGuards", {
      interceptors: interceptors?.length, sameInterceptors: interceptors === worker?.interceptors,
      approvals: approvals !== undefined, sameApprovals: approvals === worker?.approvals,
      hooks: sources.map(({ source, facts }) => [shared.has(source), facts]),
    })
  }
}

type Choice = {
  copy: boolean; configured: "configured"
  template: Omit<Extract<WorkerSetupReceipt, { kind: "template" }>, "agentId"> | null
  identity: "member" | "selected"
  patch: Partial<Pick<AgentDefinition, "tools" | "nativeTools" | "skills">> | null
  omit: (keyof AgentDefinition)[]
  layers: ("base" | "factory")[]
  session: ("options" | "hooks" | "registry")[]
  indices: number[]
  definition: "template" | "strip" | "reuse" | "override" | "clone"
  access: "own" | "inherit" | "strip"
}

function overlayFacts(
  source: WorkerSetupRequest["select"]["key"], inherit: boolean | undefined, definition: DefinedAgent,
  config: Partial<AgentSessionOptions>, template?: Pick<AgentSession, "definition">, entries?: [string, unknown][], overlay?: string,
) {
  const compaction = template?.definition.compaction
  return {
    source, overlay, inherit: captureLimit(inherit), keys: Reflect.ownKeys(config), compactionMatches: config.compaction === compaction,
    tools: config.tools !== undefined, frozen: Object.isFrozen(definition), ownId: Object.hasOwn(definition, "id"),
    toolCount: definition.tools?.length,
    overrides: entries?.map(([key, value]) => [key, value !== undefined, value === compaction]),
  }
}

export function workerOverlay(...args: Parameters<typeof overlayFacts>) {
  return agentPolicy<Choice>("teamPortWorkerOverlay", overlayFacts(...args))
}

function createWorkerSession(
  definition: DefinedAgent, options: AgentSessionOptions, choice: Choice,
): AgentSession {
  if (choice.definition === "reuse") return new AgentSession(definition, options)
  const base = choice.copy ? { ...definition } : definition
  for (const key of choice.omit) Reflect.deleteProperty(base, key)
  const worker = cloneAgent(base, { id: definition.id, ...choice.patch })
  // Run the SDK constructor directly. An inherited createSession method
  // must never grant more capabilities than the selected worker definition.
  constructingWorkers.set(options, worker)
  try { return new AgentSession(worker, options) }
  finally { constructingWorkers.delete(options) }
}

/** Retain the user callbacks and session inputs at team construction. */
export function captureWorkerSetup(options: ManagedAgentTeamOptions, host: AgentSession, receiver: ManagedAgentTeamOptions) {
  const { lead, workerTemplate, workerFactory, workerSessionOptionsFactory, inheritLeadTools,
    leadSessionOptions, lifecycleHooks, registry, workerSessionOptions } = options
  const definition = host.definition
  const base = { ...workerSessionOptions }
  const binding = agentPolicy<{ source: WorkerSetupRequest["select"]["key"]; projection: Choice | null; hooks: HookLayers; guards: WorkerGuards | null; overlay: WireAction }>("teamPortWorkerSource", {
    staticOverlay: workerSessionOptionsFactory === undefined
      ? overlayFacts("template", inheritLeadTools, lead, base, { definition }) : undefined,
    optionsFactory: workerSessionOptionsFactory !== undefined, factory: workerFactory !== undefined, template: workerTemplate !== undefined,
    leadOptions: leadSessionOptions !== undefined, common: lifecycleHooks !== undefined,
    inherit: captureLimit(inheritLeadTools), same: definition === lead, frozen: Object.isFrozen(lead),
    code: lead.experimentalCodeMode !== undefined, skills: lead.skills?.length,
  })
  return {
    ...binding, host, receiver, base, lead, workerTemplate, workerFactory, workerSessionOptionsFactory, inheritLeadTools,
    guards: binding.guards ? () => binding.guards! : workerGuards(leadSessionOptions!, lifecycleHooks), lifecycleHooks, registry,
    leadInstructions: lead.instructions, workerInstructions: workerTemplate?.instructions,
  }
}

/** Call the user factories in order, then return one captured configuration receipt. */
export async function setupManagedWorker(
  engine: WorkerSetupEngine,
  member: number,
  {
    receiver, source, host, projection, hooks, overlay: launchOverlay, base, leadInstructions, workerInstructions,
    lead, workerTemplate, workerFactory, workerSessionOptionsFactory, inheritLeadTools,
    guards, lifecycleHooks, registry,
  }: ReturnType<typeof captureWorkerSetup>,
  parent: AbortSignal, timeoutMs?: number, visitor?: ManagedAgentTeamOptions["onWorkerEvent"],
): Promise<ConfiguredWorker> {
  const command = await engine.beginWorkerSetup(member, runStamp(), source, leadInstructions, workerInstructions)
  const scoped = workerSetupScope(parent, command.timeoutMs)
  const { signal, deadline: timer } = scoped
  const complete = (outcome: WorkerSetupReceipt) => {
    const agent = prepared?.agent
    const drive = agent && {
      format: agent.definition.outputFormat?.type, skills: agent.definition.skills.length, extra: agent.options.skills?.length, mode: agent.definition.mode,
      native: agent.definition.nativeTools.length, instructions: agent.definition.instructions.length,
      noop: agent.options.observation === NOOP_OBSERVATION_PORT, timeout: timeoutMs !== undefined, visitor: visitor !== undefined,
    }
    return engine.finishWorkerSetup({ member, id: command.id, stamp: runStamp(), outcome, drive })
  }
  let prepared: WorkerCapabilities | undefined
  let failure: { cause: unknown } | undefined
  let outcome: WorkerSetupReceipt
  try {
    const { request } = command
    const selected = performWire<ReturnType<typeof launchFactory<DefinedAgent>> & { admitted?: Choice | null }>(command.select, {
      factory: () => launchFactory(() => Reflect.apply(workerFactory!, receiver, [request]), signal),
      template: () => ({ kind: "value", value: lead, admitted: projection }),
      worker: () => ({ kind: "value", value: cloneAgent(workerTemplate!, command.definition!) }),
      lead: () => ({ kind: "value", value: cloneAgent(lead, command.definition!) }),
    })
    const agentDefinition = selected.kind === "pending" ? await selected.promise : selected.value
    const options = performWire<ReturnType<typeof launchFactory<Partial<AgentSessionOptions>>> | null>(launchOverlay, {
      factory: () => launchFactory(() => Reflect.apply(workerSessionOptionsFactory!, receiver, [request]), signal),
    })
    const overlay = options?.kind === "pending" ? await options.promise : options === null ? undefined : await options.value
    signal.throwIfAborted()
    const entries = overlay == null ? undefined : Object.entries(overlay)
    const choice = selected.admitted ?? workerOverlay(command.select.key, inheritLeadTools, agentDefinition, base, host, entries, overlay === null ? "null" : typeof overlay)
    if (choice.template) {
      prepared = { agent: host, catalog: { tools: inheritedWorkerTools(host), lifecycle: undefined } }
      outcome = { ...choice.template, agentId: request.name }
    } else {
      const layers = { base, factory: Object.fromEntries(choice.indices.map(index => entries![index]!)) }
      const config = choice.layers.reduce<Partial<AgentSessionOptions>>((out, key) => ({ ...out, ...layers[key] }), {})
      const definition = choice.identity === "member" ? cloneAgent(lead, command.definition!) : agentDefinition
      const parts = { options: config, hooks: memberHooks(hooks, lifecycleHooks, config.lifecycleHooks),
        registry: { registry } }
      const session = choice.session.reduce<Partial<AgentSessionOptions>>((out, key) => ({ ...out, ...parts[key] }), {})
      const agent = createWorkerSession(definition, session as AgentSessionOptions, choice)
      const catalog = captureWorkerSession(agent)
      const inheritance = choice.access === "inherit" ? guards(config) : undefined
      prepared = { agent, catalog }
      outcome = { kind: choice.configured, config: catalog.configuration, agentId: definition.id,
        ...(inheritance === undefined ? {} : { inheritance }) }
    }
  } catch (error) {
    failure = { cause: error }
    outcome = requireRustRuntime().coreJsGlue("diagnosticError", ["workerSetup", error, parent.aborted]) as WorkerSetupReceipt
  } finally {
    scoped.dispose()
  }
  function release() {
    if (prepared && prepared.agent !== host) void prepared.agent.close().catch(() => undefined)
  }
  let result: WorkerSetupResult
  let settlement: ReturnType<typeof setupSettlement>
  try {
    result = await complete(outcome)
    settlement = "settlement" in result ? result.settlement :
      setupSettlement(result, prepared !== undefined, failure !== undefined, parent.aborted, timer?.reason != null)
  } catch (cause) {
    release()
    throw cause
  }
  if (settlement.release) release()
  return performWire<ConfiguredWorker>(settlement.action, {
    get timer() { return timer!.reason },
    get timeout() { return new DOMException(settlement.message, settlement.errorName) },
    get rethrow() { return failure!.cause },
    get abort() { return parent.reason },
    get failure() { return new Error(settlement.message) },
    get lost() { return new Error(settlement.message) },
    ready: () => Object.assign(prepared!, result) as ConfiguredWorker,
  })
}

export function setupSettlement(result: WorkerSetupResult, prepared: boolean, thrown: boolean, aborted: boolean, timer: boolean) {
  return agentPolicy<{
    action: { op: "throw"; key: string } | { op: "callUser"; key: "ready"; args: [] }
    release: boolean; message?: string; errorName?: string
  }>("teamPortWorkerResult", {
    kind: result.kind, expired: "expired" in result ? result.expired : undefined,
    message: "message" in result ? result.message : undefined, prepared, thrown, aborted, timer,
  })
}
