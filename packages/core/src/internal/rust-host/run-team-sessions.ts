import { sessionFlow } from "./session-flow.ts"
import { sessionBinding } from "./session-bindings.ts"
import { teamError } from "./run-team-error.ts"
import { parkDrive, type Parked, type Cancel } from "./run-team-park.ts"
import { queueBindings, type TeamLease } from "./run-team-setup-batch.ts"
import { sessionPublication, type UpdateSinks } from "./run-team-publication.ts"
import { teamChannel } from "./run-channels.ts"
import { teamCommands } from "./run-team-commands.ts"
import type { TeamEngine } from "./run-ports.ts"
import type { AgentTeamEvent } from "../../agent/team/types.ts"
import type { ProgressAction } from "./run-team-progress.ts"
import type { ManagedAgentSpawnRequest } from "../../agent/team/managed-types.ts"
import { type SessionRunPort } from "./run-host-executor.ts"
import type { SessionTransport } from "./run-engine-session.ts"
import type { RunEventsHandle } from "./run-engine-stream.ts"
import { teamControlEffects, type ControlStep } from "./run-team-grants.ts"
import type { WorkerSetupEngine } from "./run-worker-setup.ts"
import { applyTeam, configureManaged, admitLocal, admitSession, beginDispose, finishDispose, reserveSetups,
  completeSetups } from "./run-team-ports.ts"
import { memberQueue } from "./run-team-setup-batch.ts"
import { runStamp } from "./run-engine-effects.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"

import type { Redirect, LocalWakes, HostAdmission, Update, Admission, LocalAdmission } from "./run-team-wire.ts"
export type { TeamActivation, CallerMail, LocalWakes, HostAdmission } from "./run-team-wire.ts"

export type { TeamEngine } from "./run-ports.ts"

export type { MemberEffectTransport } from "./run-team-drive.ts"
import { memberDrives, type Waiter, type MemberEffectTransport } from "./run-team-drive.ts"

/** Holds callbacks and batches ready replies from independent member ports. */
export function teamSessionPorts(
  engine: TeamEngine,
  ready?: (member: number) => void,
  admit?: (description: HostAdmission, transport: MemberEffectTransport) => void,
  cancelMember?: Cancel,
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
  const bound = drives(engine, queue, cancelMember, persistence)
  const { deliver } = bound.members
  function publishBatch(batch: Map<number, Waiter>) {
    const refuse = (member: number, error: unknown) => {
      batch.get(member)?.reject(error)
      batch.delete(member)
    }
    publishUpdate(applyTeam(engine, Array.from(batch.values(), waiter => waiter.command), refuse), batch)
  }
  const sinks: Omit<UpdateSinks, "reply"> = {
    ...bound.dispatch(admit),
    timeline: events => notify?.timeline(events), progress: actions => advanceProgress?.(actions),
    ready: member => ready?.(member), wake: update => notify?.wake(update),
  }
  function publishExternal<T>(encoded: string): T {
    const update = JSON.parse(encoded) as Update & { value: T }
    publishUpdate(update)
    return update.value
  }
  function publishUpdate(update: Update, batch?: Map<number, Waiter>) {
    sessionPublication(update, sinks, batch && ((member, publication) => deliver(batch.get(member)!, publication)))
  }
  const executeControl = teamControlEffects(engine, publishExternal<ControlStep>, cancelMember, notify?.awaitSetup)
  const beginSetup = reserveSetups(engine, publishExternal)
  const workerSetup: WorkerSetupEngine = {
    beginWorkerSetup(member, stamp, source, lead, worker) {
      return beginSetup({ member, stamp, source, lead, worker })
    },
    finishWorkerSetup: completeSetups(engine, publishExternal),
  }
  const commands = teamCommands(engine, publishExternal)
  function workerAt(address: string) {
    const view = commands.workerAt(address)
    return view?.worker ? view : null
  }
  return { ...commands, memberAt: commands.workerAt, workerAt, workerSetup,
    ...sessionMethods(bound, publishUpdate, notify),
    executeControl, ...workerCommands(engine, publishExternal) }
}

function workerCommands(engine: TeamEngine, publishExternal: <T>(encoded: string) => T) {
  function transferWorker(member: number) {
    publishExternal(engine.apply(JSON.stringify([{ kind: "transfer", member, input: runStamp() }])))
  }
  function endingWorkers(drained: number[]) {
    return JSON.parse(engine.beginDispose(JSON.stringify({ ...runStamp(), drained }))) as number[]
  }
  function detachWorker(member: number) {
    publishExternal(engine.apply(JSON.stringify([{ kind: "detach", member, input: runStamp() }])))
  }
  function failStart(member: number, generation: number, message: string) {
    const input = { message, stamp: runStamp() }
    publishExternal(engine.apply(JSON.stringify([{ kind: "failStart", member, generation, input }])))
  }
  function observeRun(member: number, generation: number, delivered?: AbortSignal) {
    const input = delivered ? [runStamp(), diagnosticErrorCode(delivered.reason) ?? null] : null
    publishExternal(engine.apply(JSON.stringify([{ kind: "observe", member, generation, input }])))
  }
  function releaseDelivery(member: number): boolean {
    const packet = engine.advanceLeadJoin(JSON.stringify({ releaseDelivery: member, stamp: runStamp() }))
    return JSON.parse(packet)
  }
  function expireClock(clock: number) {
    const answer = engine.advanceLeadJoin(JSON.stringify({ elapsed: clock, stamp: runStamp() }))
    return publishExternal<"done" | { wake: string } | { interrupt: number }>(answer)
  }
  return { detachWorker, transferWorker, endingWorkers, failStart, observeRun, expireClock, releaseDelivery }
}

type SessionMethods = {
  interruptWait(member?: number): void
  configure(configuration: unknown): SessionTransport & ReturnType<typeof configure>
  spawnLocal(request: ManagedAgentSpawnRequest, stamp: ReturnType<typeof runStamp>, signal?: AbortSignal,
    intercept?: () => boolean, running?: boolean): LocalAdmission & MemberEffectTransport
  admitWorker(input: unknown): Admission & SessionTransport
  beginDispose(supplied: boolean): { plan: ReturnType<typeof beginDispose>["value"]; publish(): void }
  finishDispose(): string
  admit(batch: readonly { member: number; config: unknown }[]): void
  port(member: number, events?: RunEventsHandle): SessionRunPort
  remove(member: number): void
  free(): void
}

type Decision = "proceed" | "keep" | { release: TeamLease }

function permit(drive: object) {
  const result = sessionBinding<Decision | { error: string }>({ drive })
  if (typeof result === "object" && "error" in result) throw new Error(result.error)
  return result
}

const handles = () => ({})
type Queue = ReturnType<typeof memberQueue<Waiter>>
type Delivery = Pick<UpdateSinks, "resume" | "admit" | "redirect">
type AdmissionSink = Parameters<typeof teamSessionPorts>[2]

function drives(engine: TeamEngine, queue: Queue, cancel: Cancel | undefined,
  persistence: Parameters<typeof memberDrives>[3]) {
  const parked = new Map<number, Parked>()
  const state = { parked, queue, cancel, persistence }
  const ports = queueBindings()
  let lease = ports.active
  function enqueue(waiter: Waiter) {
    const gate = lease.enqueue
    if (gate.action === "reject") return waiter.reject(new Error(gate.message))
    queue.add(waiter.command.member, waiter)
  }
  const members = memberDrives(engine, { enqueue }, frame => parkDrive(state, frame), persistence)
  function attached(operation: string, member: number) {
    return permit({ [operation]: { attached: lease.lookup && engine.hasMember(member) } })
  }
  function redirect(receipt: Redirect) {
    if (!cancel) throw new Error(ports.missing.redirect)
    const { member, retiring: generation } = receipt
    const reject = (error: unknown) => parked.get(member)?.reject(error)
    void cancel(member, new Error(ports.redirect)).then(() => {
      if (attached("redirect", member) === "keep") return
      const input = { receipt, stamp: runStamp() }
      enqueue({ command: { kind: "redirectReceipt", member, generation, input }, resolve() {}, reject })
    }, reject)
  }
  function dispatch(admit: AdmissionSink): Delivery {
    return {
      redirect,
      resume(member, publication) {
        const waiter = parked.get(member)
        if (!waiter) throw new Error(ports.missing.resume)
        members.deliver(waiter, publication)
      },
      admit(value) {
        if (!admit) throw new Error(ports.missing.admit)
        admit(value, members.memberTransport(value.member, value.instructions, value.toolScope))
      },
    }
  }
  function access() {
    if (lease.access === "reject") throw new Error(lease.message)
  }
  return { members, attached, enqueue, parked, dispatch, access, engine, queue,
    lease: () => lease, install(next: TeamLease) { lease = next } }
}

type Drives = ReturnType<typeof drives>

function local({ access, engine, members }: Drives, notify: Parameters<typeof teamSessionPorts>[5]) {
  const spawn: SessionMethods["spawnLocal"] = (request, stamp, signal, intercept, running) => {
    access()
    const row = admitLocal(engine, request, stamp, signal, intercept, running)
    if ("fault" in row) {
      if (row.timeline != null) notify?.timeline(row.timeline)
      if (row.fault.abort) signal?.throwIfAborted()
      throw teamError(row.fault)
    }
    return { ...row, ...members.memberTransport(row.member, row.instructions, row.toolScope) }
  }
  return spawn
}

function configure(engine: TeamEngine, configuration: unknown) {
  let setup: ReturnType<typeof configureManaged>
  try { setup = configureManaged(engine, configuration) }
  catch (error) { throw new TypeError((error as Error).message) }
  if ("fault" in setup) throw teamError(setup.fault)
  return setup
}

function sessionMethods(bound: Drives, publish: (packet: Update) => void,
  notify: Parameters<typeof teamSessionPorts>[5]): SessionMethods {
  const { access, engine, queue, parked, members, enqueue, attached, install, lease } = bound
  const owner = { engine }
  const ports = queueBindings()
  return {
    interruptWait(member = ports.lead) { parked.get(member)?.interrupt() },
    configure(configuration) {
      access()
      const setup = configure(engine, configuration)
      const transport = members.transport(ports.lead)
      sessionFlow(handles, "teamAttach", owner, transport)
      return { ...transport, ...setup, toolSlots: setup.toolScope?.slots }
    },
    spawnLocal: local(bound, notify),
    admitWorker(input) {
      access()
      const admission = admitSession(engine, input)
      return { ...admission, ...members.transport(admission.member) }
    },
    beginDispose(supplied) {
      const packet = beginDispose(engine, { supplied })
      return { plan: packet.value, publish: () => publish(packet) }
    },
    finishDispose() {
      const packet = finishDispose(engine)
      const boundary = packet.lastIndexOf("\n")
      install(JSON.parse(packet.slice(boundary + 1)) as TeamLease)
      sessionFlow(handles, "teamDispose", owner)
      return packet.slice(0, boundary)
    },
    admit(batch) {
      access()
      engine.admit(JSON.stringify(batch))
    },
    port(member, events) {
      attached("port", member)
      return teamChannel(engine, member, command => new Promise((resolve, reject) => {
        attached("send", command.member)
        enqueue({ command, resolve, reject })
      }), events)
    },
    remove(member) {
      permit({ remove: { busy: engine.driveBusy(member), pending: queue.pending.has(member) } })
      engine.remove(member)
    },
    free() {
      if (lease().free === "ignore") return
      const result = permit({ free: { busy: engine.driveBusy(), pending: queue.pending.size } })
      if (typeof result !== "object") return
      engine.clear()
      install(result.release)
      sessionFlow(handles, "teamFree", engine)
    },
  }
}
