import { callbackHost } from "./run-managed-team.ts"
import { nextSessionCommand } from "./run-host-executor.ts"
import { sessionFlow } from "./session-flow.ts"
import { hostError } from "./session-bindings.ts"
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
import { applyTeam, configureManaged, admitLocal, admitSession, beginDispose, finishDispose, reserveSetups,
  completeSetups } from "./run-team-ports.ts"
import { memberQueue } from "./run-team-setup-batch.ts"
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
  const state = { engine, notify, ports, queue, persistence, methods: undefined as unknown as SessionMethods,
    add: (waiter: Waiter) => queue.add(waiter.command.member, waiter), enqueue: undefined as unknown as (
      waiter: Waiter) => void, cancelMember, admit, publishUpdate,
    drives: undefined as ReturnType<typeof memberDrives> | undefined }
  const actions = sessionFlow<Actions>(portHost, "teamPorts", state)
  const { deliver } = state.drives = memberDrives(engine, state, actions.park, persistence)
  function publishBatch(batch: Map<number, Waiter>) {
    const refuse = (member: number, error: unknown) => {
      batch.get(member)?.reject(error)
      batch.delete(member)
    }
    publishUpdate(applyTeam(engine, Array.from(batch.values(), waiter => waiter.command), refuse), batch)
  }
  const sinks: Omit<UpdateSinks, "reply"> = {
    resume: actions.resume, admit: actions.admitMember, redirect: actions.redirect,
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
  function detachWorker(member: number) {
    publishExternal(engine.apply(JSON.stringify([{ kind: "detach", member, input: runStamp() }])))
  }
  function failStart(member: number, generation: number, message: string) {
    const input = { message, stamp: runStamp() }
    publishExternal(engine.apply(JSON.stringify([{ kind: "failStart", member, generation, input }])))
  }
  return { ...teamCommands(engine, publishExternal), workerSetup, ...state.methods,
    executeControl, detachWorker, failStart }
}

type SessionMethods = {
  interruptWait(member?: number): void
  configure(configuration: unknown): SessionTransport & ReturnType<typeof configureManaged>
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
type Actions = Pick<UpdateSinks, "resume" | "redirect"> & {
  park: Parameters<typeof memberDrives>[2]
  admitMember: UpdateSinks["admit"]
}

function portHost() {
  return {
    ...callbackHost(), nextSessionCommand, stopTimer: (timer: ReturnType<typeof setTimeout>) => clearTimeout(timer),
    timer: (run: () => void, delay: number) => setTimeout(run, Math.ceil(delay)), agentPolicy, hostError,
    configureManaged, admitLocal, admitSession, beginDispose, finishDispose, runStamp,
    merge: (a: object, b: object) => ({ ...a, ...b }),
    withSlots: (a: object, b: ReturnType<typeof configureManaged>) => ({ ...a, ...b, toolSlots: b.toolScope?.slots }),
    channel: (engine: TeamEngine, member: number, send: (command: Command, resolve: (publication: Publication) => void,
      reject: Waiter["reject"]) => void, events?: RunEventsHandle) =>
      teamChannel(engine, member, command => new Promise((resolve, reject) => send(command, resolve, reject)), events),
    split(packet: string) {
      const boundary = packet.lastIndexOf("\n")
      return [JSON.parse(packet.slice(boundary + 1)), packet.slice(0, boundary)]
    },
    admit: (engine: TeamEngine, batch: unknown) => engine.admit(JSON.stringify(batch)),
    ignore() {},
  }
}
