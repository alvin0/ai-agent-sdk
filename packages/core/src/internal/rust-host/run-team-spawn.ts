import type { ManagedAgentSpawnRequest, ManagedAgentWorker } from "../../agent/team/managed-types.ts"
import { deferred } from "./executor.ts"
import { freezePacket } from "./freeze-packet.ts"
import { hasRun } from "./run-engine-session.ts"
import { runStamp } from "./run-engine-effects.ts"
import { rejectedSpawnView } from "./run-team-views.ts"
import type { TerminalTeam } from "./run-team-views.ts"
import type { teamSessionPorts } from "./run-team-sessions.ts"
import { sessionBinding } from "./session-bindings.ts"

type Team = ReturnType<typeof teamSessionPorts>
type Admission = ReturnType<Team["spawnLocal"]>
type State = {
  lead: Parameters<typeof hasRun>[0]
  terminal?: TerminalTeam
  opened: ReturnType<typeof runStamp>
  team: Team
  hostSends?: () => boolean
  closedSignal: AbortSignal
  effects: {
    dispatch(event: unknown): void
    attach(entry: Admission, admission: Promise<void>): void
    timeline(events: Admission["timeline"]): void
    wake(row: Admission): void
    ensure(id: number, signal?: AbortSignal): Promise<{ worker: ManagedAgentWorker }>
    activate(id: number): void
    release(id: number): void
    cancelSetup(id: number, reason: unknown): Promise<void>
    closeWorker(name: string, reason: unknown): Promise<unknown>
    lookup(name: string): { hold: boolean }
  }
  capabilities: Map<number, { pending?: Promise<unknown> }>
  holds: Map<number, () => void>
  surface: { markPending(name: string, until: Promise<void>): void }
}

function admit(state: State, admission: Promise<void>, request: ManagedAgentSpawnRequest, signal?: AbortSignal) {
  const { terminal, effects } = state
  if (terminal?.rejection !== undefined) {
    const row = terminal.rejection
    const view = rejectedSpawnView(row, request, state.opened, runStamp())
    terminal.rejection = { ...row, sequence: view.next }
    effects.dispatch(view.event)
  }
  state.closedSignal.throwIfAborted()
  const entry = state.team.spawnLocal(request, runStamp(), signal, state.hostSends, hasRun(state.lead))
  effects.attach(entry, admission)
  effects.timeline(entry.timeline)
  effects.wake(entry)
  return entry
}

async function join(state: State, id: number, task: ReturnType<State["effects"]["ensure"]>, signal?: AbortSignal) {
  try {
    const prepared = await task
    return freezePacket(prepared.worker)
  } catch (error) {
    state.closedSignal.throwIfAborted()
    const setupFailure = { aborted: Boolean(signal?.aborted), attached: state.capabilities.has(id) }
    const action = sessionBinding<{ kind: "cancelSetup" | "throw" }>({ operation: { setupFailure } })
    if (action.kind === "cancelSetup") await state.effects.cancelSetup(id, signal!.reason)
    throw error
  }
}

function mark(state: State, entry: Admission, release: boolean) {
  const { member, worker: { name } } = entry
  const { surface, effects } = state
  if (!effects.lookup(name).hold) return undefined
  const held = deferred<void>()
  state.holds.set(member, held.resolve)
  const done = () => effects.release(member)
  void state.capabilities.get(member)?.pending?.then(done, done)
  try { surface.markPending(name, held.promise) }
  catch (error) {
    if (release) done()
    return effects.closeWorker(name, error).then(() => { throw error })
  }
  return undefined
}

async function publish(state: State, admission: Promise<void>,
  request: ManagedAgentSpawnRequest, signal?: AbortSignal) {
  const entry = admit(state, admission, request, signal)
  const { member, worker, launch, ready } = entry
  const setup = launch.setup ? state.effects.ensure(member, signal) : undefined
  for (const id of ready) state.effects.activate(id)
  const admitted = setup ? await join(state, member, setup, signal) : freezePacket(worker)
  if (launch.hold) await mark(state, entry, launch.hold.args[0])
  return admitted
}

export function spawnWorker(state: State, request: ManagedAgentSpawnRequest, signal?: AbortSignal) {
  const admission = deferred<void>()
  const response = publish(state, admission.promise, request, signal)
  // Hand the caller its admission before the worker can enter SubagentStart.
  // Immediate quiet mail and closeWorker both run in the spawn continuation.
  const release = () => queueMicrotask(admission.resolve)
  void response.then(release, release)
  return response
}
