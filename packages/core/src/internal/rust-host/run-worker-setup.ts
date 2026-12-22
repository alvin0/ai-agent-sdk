import { requireRustRuntime } from "../rust-runtime/index.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { launchFactory } from "./run-worker-factory.ts"
import { captureLimit, constructingWorkers, valueTag } from "./session-bindings.ts"
import { agentPolicy } from "./agent-policy.ts"
import { cloneAgent, type DefinedAgent } from "../../agent/define/definition.ts"
import { AgentSession, type AgentSessionOptions } from "../../agent/define/session.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { workerSetupScope } from "./run-team-scopes.ts"
import { runStamp } from "./run-engine-effects.ts"
import { states } from "./run-session-lease.ts"
import { sessionDiagnostics, hostError } from "./session-bindings.ts"
import { captureWorkerSession } from "./run-engine-session.ts"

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
// Keep spread iteration, user array methods and property enumeration in JS.
function captureHooks(common: Hooks, worker: Team["workerSessionOptions"], lead: NonNullable<Team["leadSessionOptions"]>) {
  const shared = new Set([...hookSources(common), ...hookSources(worker?.lifecycleHooks)])
  const sources = hookSources(lead.lifecycleHooks).map(source => ({
    source, facts: Object.entries(source).map(([name, rows]) =>
      [name, Array.isArray(rows) ? rows.map(row => captureLimit(row.async)) : null]),
  }))
  return () => sources.map(({ source, facts }) => [shared.has(source), facts])
}

export function workerGuards(lead: NonNullable<Team["leadSessionOptions"]>, common: Hooks) {
  return (worker: Team["workerSessionOptions"]) =>
    requireRustRuntime().coreJsGlue("sessionSetup", ["workerGuards", lead, common, worker, captureHooks]) as WorkerGuards
}

export function overlayFacts(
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

/** Retain the user callbacks and session inputs at team construction. */
export function captureWorkerSetup(options: ManagedAgentTeamOptions, host: AgentSession, receiver: ManagedAgentTeamOptions) {
  const { lead, workerTemplate, workerFactory, workerSessionOptionsFactory, inheritLeadTools,
    leadSessionOptions, lifecycleHooks, registry, workerSessionOptions } = options
  const definition = host.definition
  const base = { ...workerSessionOptions }
  const binding = agentPolicy<{ source: WorkerSetupRequest["select"]["key"]; guards: WorkerGuards | null }>("teamPortWorkerSource", {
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

function workerDriveFacts(agent: AgentSession, timeoutMs: unknown, visitor: unknown) {
  return {
    format: agent.definition.outputFormat?.type, skills: agent.definition.skills.length, extra: agent.options.skills?.length, mode: agent.definition.mode,
    native: agent.definition.nativeTools.length, instructions: agent.definition.instructions.length,
    noop: agent.options.observation === NOOP_OBSERVATION_PORT, timeout: timeoutMs !== undefined, visitor: visitor !== undefined,
  }
}

export function workerSetupHost() {
  return {
    AgentSession, cloneAgent, constructingWorkers, workerSetupScope, memberHooks,
    captureWorkerSession, states, sessionDiagnostics, hostError, overlayFacts,
    startFactory(factory: Function, receiver: unknown, request: unknown, signal: AbortSignal) {
      return launchFactory(() => Reflect.apply(factory, receiver, [request]), signal)
    },
    setupPort(engine: WorkerSetupEngine, inputs: ReturnType<typeof captureWorkerSetup>, visitor: unknown) {
      const { source, leadInstructions, workerInstructions } = inputs
      return {
        begin: (member: number) => engine.beginWorkerSetup(member, runStamp(), source, leadInstructions, workerInstructions),
        facts: (agent: AgentSession, timeout: unknown) => workerDriveFacts(agent, timeout, visitor),
        finish: (member: number, id: number, outcome: WorkerSetupReceipt, drive: object | undefined) =>
          engine.finishWorkerSetup({ member, id, stamp: runStamp(), outcome, drive }),
      }
    },
    preparedWorker: (agent: AgentSession, catalog: object, result: object) => Object.assign({ agent, catalog }, result),
    templateOutcome: (template: object, agentId: string) => ({ ...template, agentId }),
    overlayType: valueTag,
    selectedEntries: (entries: [string, unknown][], indices: number[]) => Object.fromEntries(indices.map(i => entries[i]!)),
    copyLayers: (...layers: object[]) => layers.reduce((out, layer) => ({ ...out, ...layer }), {}),
  }
}
