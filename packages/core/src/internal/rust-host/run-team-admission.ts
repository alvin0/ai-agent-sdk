import { memberSessionSnapshot } from "./run-engine.ts"
import { hasRunEngineAdapterLookup } from "./run-engine-registry.ts"
import type { teamDeliveryConfig } from "./run-team-delivery-config.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { AgentDefinition } from "../../agent/define/definition.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { entrySnapshot, optionKeys } from "./entry-snapshot.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

const layout = {
  tagFunctions: true,
  opaque: new Set(["lead", "workerTemplate", "team", "registry", "memory", "messageBoard", "lifecycleHooks"]),
  shallow: new Set(["workerSessionOptions", "leadSessionOptions", "progressUpdates", "collaboration", "tools",
    "leadOnlyTools"]),
  inherited: new Map([
    ["leadSessionOptions", ["hooks", "runtimeLimits", "lifecycleHooks", "tools", "observation"]],
    ["roles", ["name", "description", "whenToUse", "instructions", "tools", "context", "memory"]],
  ]),
  receivers: new Set([""]), descriptors: new Set<PropertyKey>(), symbols: [], brands: [],
}

type Admission = {
  workerUsesLeadTools: boolean
  checkInheritedTools: boolean
  stripInherited: boolean
  create: boolean
  hasSetup: boolean
  observation: import("./run-worker-observation.ts").WorkerObservation
  error?: TeamFault
}

export function captureManaged(source: ManagedAgentTeamOptions) {
  const keys = optionKeys(source, queueBindings().managedOptions)
  const { value, packet } = entrySnapshot(source, "managedTeam", layout, keys)
  const admission = JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as Admission
  if (admission.error) throw teamError(admission.error)
  return { options: value, admission }
}

export type ManagedBinding = {
  closeTimeoutMs: number; leadName: string; teamId: string | null; allocateId: boolean;
    surface: "create" | "rebind" | "install"
  customDelivery: boolean; customCancel: boolean; limit: number; lead: number
  delivery: "quiet"; followup: "wakeup"; emptyView: string; emptyCatalog: string
  store: boolean; memory: boolean; collaboration: boolean; progress: boolean; mail: "message" | "send"
  access: object; workerTools: unknown; leadLayers: ("options" | "hooks" | "registry")[]
  hooks: ("common" | "local")[] | null
  observerTimeoutMs: number
  error?: TeamFault
}

type Delivery = ReturnType<typeof teamDeliveryConfig>
type Previous = Pick<AgentTeam, "sendMessage" | "cancel">

const definition = (value: AgentDefinition) => ({ id: value.id, mode: value.mode })

// Keep non-numeric inputs distinct from missing numbers without coercing
// bigint or invoking a user object's toJSON/valueOf during admission.
const numberFact = (value: unknown) => value === undefined || typeof value === "number" ? value
  : { type: typeof value }

function sharedFacts(shared: AgentTeam | undefined, previous: Previous | undefined, prototype: AgentTeam) {
  const known = previous ?? prototype
  return { shared: shared !== undefined, previous: previous !== undefined,
    customSend: shared?.sendMessage !== known.sendMessage, customCancel: shared?.cancel !== known.cancel,
    sharedId: shared?.id }
}

const deliveryFacts = (delivery: Delivery) => ({ deliveryId: delivery?.id, limit: delivery?.messageByteLimit })

export function openManaged(options: ManagedAgentTeamOptions, delivery: Delivery,
  shared: AgentTeam | undefined, previous: Previous | undefined, prototype: AgentTeam, available: boolean) {
  const runtime = requireRustRuntime()
  const managedOpen = {
    available: available && delivery !== undefined, registry: hasRunEngineAdapterLookup(options.registry),
    lead: options.lead && definition(options.lead),
    worker: options.workerTemplate && definition(options.workerTemplate),
    leadSession: memberSessionSnapshot({ ...options.leadSessionOptions, registry: options.registry }),
    workerSession: memberSessionSnapshot({ registry: options.registry }),
    leadName: options.leadName, ...sharedFacts(shared, previous, prototype), ...deliveryFacts(delivery),
    commonHooks: options.lifecycleHooks !== undefined, observerMs: delivery?.observerTimeoutMs,
    memory: options.memory !== undefined,
    board: options.messageBoard !== undefined, collaboration: Boolean(options.collaboration),
    surface: options.modelToolSurface, workerTools: options.workerTeamTools,
    progressDisabled: options.progressUpdates === false, auto: options.autoLeadCoordination,
    disclosure: options.progressiveToolDisclosure, cancel: options.allowModelWorkerCancellation,
    closeTimeoutMs: numberFact(options.closeTimeoutMs), maxQueued: numberFact(options.maxQueued),
    depth: numberFact(options.depth), maxDepth: numberFact(options.maxDepth),
  }
  const binding = JSON.parse(runtime.admitSessionEntry(JSON.stringify({
    purpose: { managedOpen }, nodes: [[null, null, {}]],
  }))) as ManagedBinding
  if (binding.error) throw teamError(binding.error)
  return binding
}
