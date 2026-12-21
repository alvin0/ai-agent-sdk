import { memberSessionSnapshot } from "./run-engine.ts"
import { hasRunEngineAdapterLookup } from "./run-engine-registry.ts"
import type { teamDeliveryConfig } from "./run-team-delivery-config.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { entrySnapshot } from "./entry-snapshot.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

const layout = {
  tagFunctions: true,
  opaque: new Set(["lead", "workerTemplate", "team", "registry", "memory", "messageBoard", "lifecycleHooks"]),
  shallow: new Set(["workerSessionOptions", "leadSessionOptions", "progressUpdates", "collaboration", "tools", "leadOnlyTools"]),
  receivers: new Set<string>(), descriptors: new Set<PropertyKey>(), symbols: [], brands: [],
}

type Admission = {
  workerUsesLeadTools: boolean
  stripInherited: boolean
  create: boolean
  hasSetup: boolean
  observation: import("./run-worker-observation.ts").WorkerObservation
  error?: TeamFault
}

export function captureManaged(source: ManagedAgentTeamOptions) {
  const { value, packet } = entrySnapshot(source, "managedTeam", layout)
  const admission = JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as Admission
  if (admission.error) throw teamError(admission.error)
  return { options: value, admission }
}

export type ManagedBinding = {
  closeTimeoutMs: number; leadName: string; teamId: string | null; allocateId: boolean; surface: "create" | "rebind" | "install"
  customDelivery: boolean; customCancel: boolean; limit: number; lead: number
  delivery: "quiet"; followup: "wakeup"; emptyView: string; emptyCatalog: string
  store: boolean; memory: boolean; collaboration: boolean; progress: boolean; mail: "message" | "send"
  access: object; workerTools: unknown; leadLayers: ("options" | "hooks" | "registry")[]
  hooks: ("common" | "local")[] | null
  observers: { lead: ("team" | "local")[] | null; worker: ("team" | "local")[] | null; timeout: number }
  error?: TeamFault
}

export function openManaged(options: ManagedAgentTeamOptions, delivery: ReturnType<typeof teamDeliveryConfig>,
  shared: AgentTeam | undefined, previous: Pick<AgentTeam, "sendMessage" | "cancel"> | undefined,
  prototype: AgentTeam, available: boolean) {
  const runtime = requireRustRuntime()
  const definition = (value: AgentDefinition) => ({ id: value.id, mode: value.mode, format: value.outputFormat?.type })
  // Keep non-numeric inputs distinct from missing numbers without coercing
  // bigint or invoking a user object's toJSON/valueOf during admission.
  const numberFact = (value: unknown) => value === undefined || typeof value === "number" ? value : { type: typeof value }
  const managedOpen = {
    available: available && delivery !== undefined, keys: Object.keys(options), registry: hasRunEngineAdapterLookup(options.registry),
    lead: options.lead && definition(options.lead), worker: options.workerTemplate && definition(options.workerTemplate),
    leadSession: memberSessionSnapshot({ ...options.leadSessionOptions, registry: options.registry }, runtime),
    workerSession: memberSessionSnapshot({ registry: options.registry }, runtime),
    leadName: options.leadName, shared: shared !== undefined, previous: previous !== undefined,
    customSend: shared?.sendMessage !== (previous ?? prototype).sendMessage,
    customCancel: shared?.cancel !== (previous ?? prototype).cancel,
    sharedId: shared?.id, deliveryId: delivery?.id, limit: delivery?.messageByteLimit,
    commonHooks: options.lifecycleHooks !== undefined,
    observerMs: delivery?.observerTimeoutMs, teamObserver: delivery?.agentObserver !== undefined,
    workerObserver: options.onWorkerEvent !== undefined, memory: options.memory !== undefined, board: options.messageBoard !== undefined,
    collaboration: Boolean(options.collaboration), surface: options.modelToolSurface, workerTools: options.workerTeamTools,
    progressDisabled: options.progressUpdates === false, auto: options.autoLeadCoordination,
    disclosure: options.progressiveToolDisclosure, cancel: options.allowModelWorkerCancellation,
    closeTimeoutMs: numberFact(options.closeTimeoutMs), maxQueued: numberFact(options.maxQueued), depth: numberFact(options.depth),
    maxDepth: numberFact(options.maxDepth), spawnTimeoutMs: numberFact(options.spawnTimeoutMs),
  }
  const binding = JSON.parse(runtime.admitSessionEntry(JSON.stringify({
    purpose: { managedOpen }, nodes: [[null, null, {}]],
  }))) as ManagedBinding
  if (binding.error) throw teamError(binding.error)
  return binding
}
