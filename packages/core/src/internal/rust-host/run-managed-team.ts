import { awaitProviderEffect } from "./http-effects.ts"
import { trackHost } from "./host-executor.ts"
import { captureManaged, openManaged } from "./run-team-admission.ts"
import { finishDelivery, sendMail, beginHostWait } from "./run-team-ports.ts"
import { membersView, messagesView, workersView, terminalView, timelineView, rejectedSpawnView, workerResult } from "./run-team-views.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { memoryHost } from "./run-team-memory.ts"
import { workerLimits } from "./run-request.ts"
import { runTraceId } from "./run-entropy.ts"
import { leadLayers } from "./run-team-capture.ts"
import { teamBoard } from "./run-team-board.ts"
import { AgentTeam } from "../../agent/team/team.ts"
import { systemRandomId } from "../../platform/adapter.ts"
import { freezePacket } from "./freeze-packet.ts"
import { AgentSdkError } from "../../errors/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { runStamp } from "./run-engine-effects.ts"
import { workerSetupHost } from "./run-worker-setup.ts"
import { workerCallScope, workerAdmissionScope, controlScope } from "./run-team-scopes.ts"
import { linkedTeamEffects } from "./run-linked-team-effects.ts"
import { teamObservers } from "./run-team-observers.ts"
import { progressHost } from "./run-team-progress.ts"
import { leadSynthesis } from "./run-lead-synthesis.ts"
import { controlGrants } from "./run-team-grants.ts"
import { attachTeamCatalog } from "./run-team-catalog.ts"
import { sessionHooks, attachTeamSession, cancelOwnedSession, exposeTeamSessionOptions } from "./run-engine-session.ts"
import { driveManagedMember } from "./drive-managed-member.ts"
import { memberHost } from "./run-team-member-effects.ts"
import { receiverHandles } from "./run-team-receiver.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { waitHost } from "./run-team-waits.ts"
import { agentPolicy } from "./agent-policy.ts"
import { teamSessionPorts } from "./run-team-sessions.ts"


// Live references are owned by JS. Rust installs the callbacks and drives
// the state transitions. Keep collection allocation and ordered capture local.
function handles(binding: import("./run-team-admission.ts").ManagedBinding, shared: unknown, previous: unknown, delivery: unknown) {
  const capabilities = new Map<number, { transport: unknown; timeoutMs: unknown; pending: Promise<void>; worker: { name: string } }>()
  const controls = new Set<Promise<unknown>>()
  const deliveries = new Set<Promise<void>>()
  const holds = new Map<number, () => void>()
  const observers = new Set<(event: unknown) => void>()
  const pendingFor = (member: number) => capabilities.get(member)?.pending
  return {
    binding, shared, previous, delivery, capabilities,
    leadName: binding.leadName, leadId: binding.lead, customCancel: binding.customCancel,
    deliveryMode: binding.delivery, mail: binding.mail, closeTimeoutMs: binding.closeTimeoutMs, controls, deliveries, holds, observers,
    memberEntries: new Map(), steering: undefined, progressTimer: undefined, closing: new Map(), reserved: new WeakMap(), terminal: undefined, disposeTask: undefined,
    storeWorker(member: number, worker: { name: string }, transport: unknown, timeoutMs: unknown, pending: Promise<void>) {
      capabilities.set(member, { worker, transport, timeoutMs, pending })
    },
    forget(member: number) { capabilities.delete(member) },
    pendingFor,
    pendingGroup: (members: number[]) => members.map(pendingFor),
    pendingChanges(snapshot: Promise<void>[]) {
      const seen = new Set(snapshot)
      return Array.from(capabilities.values(), slot => seen.has(slot.pending)).indexOf(false)
    },
    // The engine supplies the ordered ready list. Resolve each held promise
    // immediately before handing the matching capability to the effect port.
    readyGroup(effects: { ready(member: number): void }, members: number[]) {
      for (const member of members) {
        holds.get(member)?.()
        holds.delete(member)
        effects.ready(member)
      }
    },
    nameOf: (member: number) => capabilities.get(member)?.worker.name,
    pending: () => Array.from(capabilities.values(), slot => slot.pending),
    hold: (member: number) => new Promise<void>(resolve => holds.set(member, resolve)),
    settle: (...tasks: Promise<unknown>[]) => Promise.allSettled([...tasks, ...controls]),
    endAll: (end: (member: number) => unknown) => Promise.allSettled(Array.from(capabilities.keys(), end)),
    observerSnapshot: () => [...observers],
  }
}

const ownedActions = new WeakMap()
const reusable = new WeakMap()
const managed = new WeakMap()

// Only the Rust-bound methods need descriptors. Preserve the managed
// signatures (wake and recordOutcome differ from AgentTeam.prototype).
const signatures = {
  dispose(_reason: unknown) {}, members() {}, snapshot() {}, messages() {}, subscribe(_listener: unknown) {},
  sendMessage(_input: unknown) {}, whenIdle(_name: unknown, _signal: unknown) {},
  followup(_from: unknown, _target: unknown, _message: unknown, _signal: unknown) {},
  markPending(_name: unknown, _until: unknown) {}, wake(_name: unknown) {},
  beginWait(_sender: unknown, _targets: unknown) {}, recordOutcome(..._args: unknown[]) {},
  detach(_name: unknown) {}, instructionsFor(_name: unknown) {}, cancel(_name: unknown, _reason: unknown) {},
}
const collaborationSignatures = {
  send(_sender: unknown, _target: unknown, _message: unknown, _signal = undefined) {}, whenMembersIdle(_signal: unknown) {},
}

function describe(signatures: object) {
  return (actions: Record<string, Function>) => {
    for (const { name, length } of Object.values(signatures)) {
      Object.defineProperties(actions[name]!, { name: { value: name }, length: { value: length } })
    }
    return actions
  }
}

export function callbackHost() {
  const bind = Function.prototype.bind
  const callbacks = Object.create(null)
  const progressMethods = describe({ parse(_args: unknown) {}, execute(_args: unknown) {} })
  const fields = new WeakMap<object, [string, Function][]>()
  return { callbacks,
    bindCallbacks(group: Record<string, Function>, state: object) {
      let entries = fields.get(group)
      if (!entries) { entries = Object.entries(group); fields.set(group, entries) }
      const actions = Object.fromEntries(entries.map(([key, fn]) => [key, Reflect.apply(bind, fn, [undefined, state])]))
      return group === callbacks.progressActions ? progressMethods(actions) : actions
    },
  }
}

function capabilities() {
  return {
    ...callbackHost(), awaitProviderEffect, publicMethods: describe(signatures),
    collaborationMethods: describe(collaborationSignatures),
    AgentTeam, AgentSdkError, requireRustRuntime, captureManaged, openManaged, handles,
    ...receiverHandles(), ownedActions, reusable, managed, queueBindings, agentPolicy, freezePacket, runStamp,
    membersView, workersView, messagesView, terminalView, timelineView, rejectedSpawnView, workerResult,
    memoryHost, teamObservers, ...memberHost, ...progressHost, leadLayers,
    ...waitHost, teamSessionPorts, systemRandomId, linkedTeamEffects, attachTeamSession, workerLimits, runTraceId,
    controlGrants, attachTeamCatalog, leadSynthesis, teamBoard, sessionHooks, exposeTeamSessionOptions,
    bindDrive(lead: Parameters<typeof driveManagedMember>[0], observation: Parameters<typeof driveManagedMember>[4],
      tools: Parameters<typeof driveManagedMember>[5], visitor: Parameters<typeof driveManagedMember>[6]) {
      return (worker: Parameters<typeof driveManagedMember>[1], active: Parameters<typeof driveManagedMember>[2], signal: AbortSignal) =>
        driveManagedMember(lead, worker, active, signal, observation, tools, visitor)
    },
    ...workerSetupHost(), workerCallScope, workerAdmissionScope, controlScope,
    endLifecycleEffect, sendMail, finishDelivery, beginHostWait, messageOf, trackHost, cancelOwnedSession,
    ignore() {},
    splitMessage(input: { signal?: AbortSignal }) {
      const { signal, ...request } = input
      return { signal, request }
    },
    captureWait(options: object) { return { ...options } },
  }
}

type ManagedEntry = (...args: readonly unknown[]) => unknown
let entry: ManagedEntry | undefined
export function managedTeamGlue<T>(_family: string, args: readonly unknown[]): T {
  entry ??= requireRustRuntime().coreJsGlue("managedFlow", [capabilities()]) as ManagedEntry
  return entry(...args) as T
}
