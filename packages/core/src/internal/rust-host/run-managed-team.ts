import { awaitProviderEffect } from "./http-effects.ts"
import { trackHost } from "./host-executor.ts"
import { captureManaged, openManaged } from "./run-team-admission.ts"
import { collaboration } from "./run-team-mail.ts"
import { beginHostWait } from "./run-team-ports.ts"
import { membersView, messagesView, workersView, terminalView, timelineView,
  workerResult } from "./run-team-views.ts"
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
import { workerCallScope, controlScope } from "./run-team-scopes.ts"
import { linkedTeamEffects } from "./run-linked-team-effects.ts"
import { teamObservers } from "./run-team-observers.ts"
import { progressHost } from "./run-team-progress.ts"
import { leadSynthesis } from "./run-lead-synthesis.ts"
import { controlGrants } from "./run-team-grants.ts"
import { attached } from "./run-team-catalog.ts"
import { callerMemory } from "./run-engine-memory.ts"
import { sessionHooks, attachTeamSession, cancelOwnedSession, hasRun, exposeTeamSessionOptions,
} from "./run-engine-session.ts"
import { driveManagedMember } from "./drive-managed-member.ts"
import { idleWait, workerDrives } from "./run-team-member-effects.ts"
import { receiverHandles } from "./run-team-receiver.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { spawnWorker } from "./run-team-spawn.ts"
import { runControl } from "./run-team-control.ts"
import { waitHost } from "./run-team-waits.ts"
import { agentPolicy } from "./agent-policy.ts"
import { callerJournal } from "./run-history-handle.ts"
import { teamSessionPorts } from "./run-team-sessions.ts"


// JS owns the live references, so the collector sees them. Rust fills the slots.
const teamCollections = () => ({ capabilities: new Map(), controls: new Set(), deliveries: new Set(), holds: new Map(),
  observers: new Set(), memberEntries: new Map(), closing: new Map(), reserved: new WeakMap(),
  early: [], sends: [] })

const ownedActions = new WeakMap()
const reusable = new WeakMap()
const managed = new WeakMap()

/** Rust lists the public name and arity of each bound callback, as `name:length` pairs. */
function describeMethods(actions: Record<string, Function>, signatures: string) {
  for (const [name, length] of signatures.split(",").map(row => row.split(":") as [string, string])) {
    Object.defineProperties(actions[name]!, { name: { value: name }, length: { value: Number(length) } })
  }
  return actions
}

export function callbackHost() {
  const bind = Function.prototype.bind
  const callbacks = Object.create(null)
  const fields = new WeakMap<object, [string, Function][]>()
  return { callbacks,
    bindCallbacks(group: Record<string, Function>, state: object) {
      let entries = fields.get(group)
      if (!entries) { entries = Object.entries(group); fields.set(group, entries) }
      const methods = Object.fromEntries(entries.map(([key, fn]) => [key, Reflect.apply(bind, fn, [undefined, state])]))
      if (group === callbacks.teamMethods) methods.whenIdle = idleWait(state, methods.whenIdle)
      return methods
    },
  }
}

function capabilities() {
  return {
    ...callbackHost(), awaitProviderEffect, describeMethods, teamCollections,
    AgentTeam, AgentSdkError, requireRustRuntime, captureManaged, openManaged, driveManagedMember,
    ...receiverHandles(), ownedActions, reusable, managed, queueBindings, agentPolicy, freezePacket, runStamp,
    membersView, workersView, messagesView, terminalView, timelineView, spawnWorker, workerResult,
    memoryHost, teamObservers, workerDrives, ...progressHost, leadLayers, ...waitHost, runControl,
    callerJournal, callerMemory,
    teamSessionPorts, systemRandomId, linkedTeamEffects, attachTeamSession, workerLimits, runTraceId,
    controlGrants, attached, leadSynthesis, teamBoard, sessionHooks, exposeTeamSessionOptions,
    ...workerSetupHost(), workerCallScope, controlScope,
    endLifecycleEffect, collaboration, beginHostWait, messageOf, trackHost, cancelOwnedSession, hasRun,
    ignore() {},
  }
}

type ManagedEntry = (...args: readonly unknown[]) => unknown
let entry: ManagedEntry | undefined
export function managedTeamGlue<T>(_family: string, args: readonly unknown[]): T {
  entry ??= requireRustRuntime().coreJsGlue("managedFlow", [capabilities()]) as ManagedEntry
  return entry(...args) as T
}
