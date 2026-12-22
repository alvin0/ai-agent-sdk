import { requireRustRuntime } from "../rust-runtime/index.ts"
import { NOOP_OBSERVATION_PORT } from "../../observation/index.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { launchFactory } from "./run-worker-factory.ts"
import { captureLimit, constructingWorkers, valueTag } from "./session-bindings.ts"
import { cloneAgent, type DefinedAgent } from "../../agent/define/definition.ts"
import { AgentSession, type AgentSessionOptions } from "../../agent/define/session.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { workerSetupScope } from "./run-team-scopes.ts"
import { runStamp } from "./run-engine-effects.ts"
import { sessionDiagnostics, hostError } from "./session-bindings.ts"
import { captureWorkerSession, states } from "./run-engine-session.ts"

export interface WorkerSetupEngine {
  beginWorkerSetup(member: number, stamp: ReturnType<typeof runStamp>, source: WorkerSetupRequest["select"]["key"], lead: string, worker?: string): Promise<WorkerSetupRequest>
  finishWorkerSetup(receipt: SetupCompletion): Promise<WorkerSetupResult>
}

import type { WorkerSetupRequest, SetupCompletion, WorkerSetupResult, WorkerGuards } from "./run-team-wire.ts"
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
  return requireRustRuntime().coreJsGlue("sessionSetup", ["overlayFacts", workerSetupHost(), source, inherit, definition, config, template, entries, overlay])
}

export function captureWorkerSetup(options: Team, host: AgentSession, receiver: Team) {
  return requireRustRuntime().coreJsGlue("sessionSetup", ["captureWorker", options, host, receiver, workerSetupHost()]) as { source: WorkerSetupRequest["select"]["key"] }
}

export function workerSetupHost() {
  return {
    workerGuards, captureLimit, overrides: (entries: [string, unknown][], compaction: unknown) => entries.map(([key, value]) => [key, value !== undefined, value === compaction]),
    AgentSession, cloneAgent, constructingWorkers, workerSetupScope, memberHooks,
    captureWorkerSession, states, sessionDiagnostics, hostError, overlayFacts,
    startFactory(factory: Function, receiver: unknown, request: unknown, signal: AbortSignal) {
      return launchFactory(() => Reflect.apply(factory, receiver, [request]), signal)
    },
    driveFacts(agent: AgentSession, timeout: boolean, visitor: boolean) {
      return { format: agent.definition.outputFormat?.type, skills: agent.definition.skills.length, extra: agent.options.skills?.length,
        mode: agent.definition.mode, native: agent.definition.nativeTools.length, instructions: agent.definition.instructions.length,
        noop: agent.options.observation === NOOP_OBSERVATION_PORT, timeout, visitor }
    },
    preparedWorker: (agent: AgentSession, catalog: object, result: object) => ({ agent, catalog, ...result }),
    templateOutcome: (template: object, agentId: string) => ({ ...template, agentId }),
    overlayType: valueTag,
    selectedEntries: (entries: [string, unknown][], indices: number[]) => Object.fromEntries(indices.map(i => entries[i]!)),
    copyLayers: (...layers: object[]) => layers.reduce((out, layer) => ({ ...out, ...layer }), {}),
  }
}
