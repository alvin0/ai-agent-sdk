import { hostError, type Diagnostic } from "./session-bindings.ts"
import { agentPolicy } from "./agent-policy.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { sessionPublication, type UpdateSinks } from "./run-team-publication.ts"
import { teamChannel } from "./run-channels.ts"
import { teamCommands } from "./run-team-commands.ts"
import type { TeamEngine } from "./run-ports.ts"
import type { AgentTeamEvent } from "../../agent/team/types.ts"
import type { ProgressAction } from "./run-team-progress.ts"
import type { ManagedAgentSpawnRequest } from "../../agent/team/managed-types.ts"
import { type Publication, type SessionRunPort } from "./run-host-executor.ts"
import type { SessionTransport } from "./run-engine-session.ts"
import type { RunEventsHandle } from "./run-engine-stream.ts"
import { teamControlEffects, type ControlStep } from "./run-team-grants.ts"
import type { WorkerSetupEngine } from "./run-worker-setup.ts"
import { applyTeam, configureManaged, admitLocal, admitSession, beginDispose, finishDispose, reserveSetups, completeSetups } from "./run-team-ports.ts"
import { memberQueue, type PortLease } from "./run-team-setup-batch.ts"
import { runStamp } from "./run-engine-effects.ts"

import type { Command, LocalWakes, HostAdmission, Update, Admission, LocalAdmission } from "./run-team-wire.ts"
export type { TeamActivation, CallerMail, LocalWakes, HostAdmission } from "./run-team-wire.ts"

export type { TeamEngine } from "./run-ports.ts"

export type { MemberEffectTransport } from "./run-team-drive.ts"
import { memberDrives, type Waiter, type MemberEffectTransport } from "./run-team-drive.ts"

/** Holds callbacks and batches ready replies from independent member ports. */
export function teamSessionPorts(
  engine: TeamEngine,
  ready?: (member: number) => void,
  admit?: (description: HostAdmission, transport: MemberEffectTransport) => void,
  cancelMember?: (member: number, reason?: unknown) => Promise<void>,
  advanceProgress?: (effects: readonly ProgressAction[]) => void,
  notify?: {
    persistence?: import("./run-team-memory.ts").MemoryHost["persistence"]
    timeline(events: readonly AgentTeamEvent[]): void
    wake(actions: LocalWakes): void
    awaitSetup?(targets: readonly number[], signal: AbortSignal): Promise<void>
  },
) {
  const persistence = notify?.persistence
  const ports = queueBindings()
  const queue = memberQueue<Waiter>(publishBatch, ports.member)
  function claimWait(member: number, source: "timer" | "abort" | "interrupt", signal: AbortSignal) {
    const action = agentPolicy<"keep" | "timer" | "abort" | "interrupt">("teamParked", {
      source, aborted: signal.aborted, pending: queue.pending.get(member)?.command.kind,
    })
    if (action !== "keep") queue.pending.delete(member)
    return action
  }
  const { parked, deliver, transport, memberTransport } = memberDrives(
    engine, enqueue, claimWait, persistence, cancelMember,
  )
  let lease = ports.active
  function requireAccess() {
    if (lease.access === "reject") throw new Error(lease.message)
  }

  function publishBatch(batch: Map<number, Waiter>): void {
    const commands = Array.from(batch.values(), waiter => waiter.command)
    const update = applyTeam(engine, commands)
    // decode_commands admits unique addresses before executing any commands.
    // apply emits one addressed reply per command, including stale generations.
    publishUpdate(update, batch)
  }

  const sinks: Omit<UpdateSinks, "reply"> = {
    resume(member, publication) {
      const waiter = parked.get(member)
      if (waiter === undefined) throw new Error(ports.missing.resume)
      deliver(waiter, publication)
    },
    admit(admission) {
      if (admit === undefined) throw new Error(ports.missing.admit)
      admit(admission, memberTransport(admission.member, admission.instructions, admission.toolScope))
    },
    timeline: events => notify?.timeline(events),
    progress: actions => advanceProgress?.(actions),
    ready: member => ready?.(member),
    wake: update => notify?.wake(update),
    redirect(redirect) {
      if (cancelMember === undefined) throw new Error(ports.missing.redirect)
      const { member, retiring } = redirect
      const signalReason = new Error(ports.redirect)
      void cancelMember(member, signalReason).then(() => {
        if (!agentPolicy<boolean>("teamPortLease", { operation: "redirect", attached: lease.lookup && engine.hasMember(member) })) return
        enqueue({
          command: { kind: "redirectReceipt", member, generation: retiring,
            input: { receipt: redirect, stamp: runStamp() } },
          resolve() {},
          reject(error) { parked.get(member)?.reject(error) },
        })
      }, error => { parked.get(member)?.reject(error) })
    },
  }

  const executeControl = teamControlEffects(engine, publishExternal<ControlStep>, cancelMember, notify?.awaitSetup)

  function enqueue(waiter: Waiter): void {
    const { member } = waiter.command
    if (lease.enqueue.action === "reject") return waiter.reject(new Error(lease.enqueue.message))
    queue.add(member, waiter)
  }

  function send(command: Command): Promise<Publication> {
    return new Promise((resolve, reject) => {
      agentPolicy("teamPortLease", { operation: "send", attached: lease.lookup && engine.hasMember(command.member) })
      enqueue({ command, resolve, reject })
    })
  }

  function port(member: number, events?: RunEventsHandle): SessionRunPort {
    agentPolicy("teamPortLease", { operation: "port", attached: lease.lookup && engine.hasMember(member) })
    return teamChannel(engine, member, send, events)
  }

  function publishExternal<T>(encoded: string): T {
    const update = JSON.parse(encoded) as Update & { value: T }
    publishUpdate(update)
    return update.value
  }

  function publishUpdate(update: Update, batch?: Map<number, Waiter>) {
    sessionPublication(update, sinks, batch && ((member, publication) => deliver(batch.get(member)!, publication)))
  }

  const beginSetup = reserveSetups(engine, publishExternal)
  const workerSetup: WorkerSetupEngine = {
    beginWorkerSetup(member, stamp, source, lead, worker) { return beginSetup({ member, stamp, source, lead, worker }) },
    finishWorkerSetup: completeSetups(engine, publishExternal),
  }

  return {
    ...teamCommands(engine, publishExternal),
    workerSetup,
    interruptLeadWait() { parked.get(ports.lead)?.interrupt?.() },
    configure(configuration: unknown) {
      requireAccess()
      const setup = configureManaged(engine, configuration)
      return { ...transport(ports.lead), ...setup, toolSlots: setup.toolScope?.slots }
    },
    spawnLocal(request: ManagedAgentSpawnRequest, stamp: { at: string; monotonicMs: number }, signal?: AbortSignal, intercept?: boolean): LocalAdmission & MemberEffectTransport {
      requireAccess()
      const admission = admitLocal(engine, request, stamp, signal, intercept)
      if ("fault" in admission) {
        if (admission.timeline != null) notify?.timeline(admission.timeline)
        const fault = agentPolicy<Diagnostic & { abort: boolean }>("teamPortSpawn", admission.fault)
        if (fault.abort) signal?.throwIfAborted()
        throw hostError(fault)
      }
      sinks.wake(admission)
      return { ...admission, ...memberTransport(admission.member, admission.instructions, admission.toolScope) }
    },
    executeControl,
    admitWorker(input: unknown): Admission & SessionTransport {
      requireAccess()
      const admission = admitSession(engine, input)
      return { ...admission, ...transport(admission.member) }
    },
    beginDispose(supplied: boolean) {
      const packet = beginDispose(engine, { supplied })
      return { plan: packet.value, publish: () => publishUpdate(packet) }
    },
    finishDispose() {
      const packet = finishDispose(engine)
      const boundary = packet.lastIndexOf("\n")
      lease = JSON.parse(packet.slice(boundary + 1)) as PortLease
      return packet.slice(0, boundary)
    },
    admit(batch: readonly { member: number; config: unknown }[]) {
      requireAccess()
      engine.admit(JSON.stringify(batch))
    },
    port,
    remove(member: number) {
      agentPolicy("teamPortLease", { operation: "remove", busy: engine.driveBusy(member), pending: queue.pending.has(member) })
      engine.remove(member)
    },
    free() {
      if (lease.free === "ignore") return
      const released = agentPolicy<PortLease>("teamPortLease", { operation: "free", busy: engine.driveBusy(), pending: queue.pending.size })
      engine.clear()
      lease = released
      engine.free?.()
    },
  }
}
