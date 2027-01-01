import type { ManagedAgentTeamOptions } from "../../agent/team/managed-types.ts"
import { memberCallScope, workerAdmissionScope, workerCallScope, workerDeadline } from "./run-team-scopes.ts"
import { mailDriver } from "./run-team-mail.ts"
import { deferred } from "./executor.ts"
import { sessionBinding } from "./session-bindings.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { queueBindings } from "./run-team-setup-batch.ts"

type Id = number
type Effect = Promise<unknown>
type Scope = AbortSignal
type Port = { activate(generation: number): Port }
type Worker = { name: string; timeoutMs?: number }
type Prepared = { worker: Worker }
type Source = { transport: Port; timeoutMs: number | undefined; prepared?: Prepared }
type Entry = {
  detachObserver?: () => void
  generation: number
  previous: Entry | undefined
  execute: Port | undefined
  cancellation: AbortController
  response: ReturnType<typeof deferred<void>>
  timeoutMs: number | undefined
  remainingMs?: number | undefined
  prepared: Prepared | undefined
  admission?: Promise<void>
  wake?: boolean | undefined
}
type Slot = Source & { worker: Worker; setup?: Promise<Prepared>; pending: Promise<void> }
type State = {
  labels: { setup: string; followup: string }
  terminal?: unknown
  closing: Map<Id, unknown>
  holds: Map<Id, () => void>
  capabilities: Map<Id, Slot>
  memberEntries: Map<Id, Entry>
  team: {
    failStart(id: Id, generation: number, message: string): void
    releaseDelivery(id: Id): boolean
    observeRun(id: Id, generation: number, delivered?: AbortSignal): void
    finishMail(replies: never[]): void
  }
  reportWake: unknown
  reportWorker: ManagedAgentTeamOptions["onWorkerEvent"]
  hosted?: boolean
  driveMember(worker: Prepared, port: Port, signal: Scope, observer: unknown): Effect
}

type Callbacks = {
  change(): void
  setupWorker(id: Id, signal: Scope, timeout?: number): Promise<Prepared>
  callerPort(worker: Prepared, active: Port): Port
  startMail(id: Id, signal: Scope): Promise<boolean>
  wakeLimit(): number | undefined
  expiredWake(name: string): void
  beginWake(id: Id, signal: Scope): Effect
  drainMail(name: string, started: Effect): Effect
  endWake(id: Id, signal: Scope, failed: boolean, answer: unknown): Effect
  endMember(id: Id): Effect
}

type Execute = { kind: "execute"; setup: boolean; send: boolean; wake: boolean }
function plan<T = { kind: "proceed" }>(worker: object) {
  const reply = sessionBinding<T & { kind: string } | { kind: "error"; message: string }>({ worker })
  if ("message" in reply) throw new Error(reply.message)
  return reply
}

function reservations(state: State, effects: Callbacks) {
  const { memberEntries, capabilities, holds } = state
  function register(id: Id, generation: number, execute: Port, source: Source) {
    const previous = memberEntries.get(id)
    if (previous) plan({ register: { previous: previous.generation, generation } })
    effects.change()
    const response = deferred<void>()
    void response.promise.catch(() => undefined)
    const { timeoutMs, prepared } = source
    memberEntries.set(id, { generation, previous, execute, cancellation: new AbortController(),
      response, timeoutMs, prepared })
    return response.promise
  }
  function attach(id: Id, worker: Worker, transport: Port, timeoutMs?: number) {
    const source = { transport, timeoutMs }
    const pending = register(id, queueBindings().firstGeneration, transport, source)
    capabilities.set(id, { worker, ...source, pending })
  }
  function rearm({ member, generation, wake, remainingMs }: {
    member: Id; generation?: number; wake?: boolean; remainingMs?: number
  }) {
    const slot = capabilities.get(member)
    if (!slot) throw new Error(state.labels.followup)
    const active = generation === undefined ? slot.transport : slot.transport.activate(generation)
    slot.pending = register(member, generation ?? queueBindings().firstGeneration, active, slot)
    const entry = memberEntries.get(member)!
    entry.wake = wake
    entry.remainingMs = remainingMs
    // A follow-up has its own clock in the issued batch.
    entry.timeoutMs = undefined
  }
  function release(id: Id) {
    holds.get(id)?.()
    holds.delete(id)
  }
  function ensure(id: Id, signal?: Scope) {
    const slot = capabilities.get(id)
    const parent = memberEntries.get(id)?.cancellation.signal
    if (!slot || !parent) throw new Error(state.labels.setup)
    return slot.setup ??= prepare(id, slot, workerAdmissionScope(parent, signal))
  }
  async function prepare(id: Id, slot: Slot, scope: ReturnType<typeof workerAdmissionScope>) {
    try {
      const prepared = await effects.setupWorker(id, scope.signal, slot.timeoutMs)
      slot.prepared = prepared
      slot.worker = prepared.worker
      return prepared
    } finally { scope.dispose() }
  }
  return { rearm, release, ensure,
    attach(entry: Port & { member: Id; worker: Worker; timeoutMs?: number }, admission: Promise<void>) {
      attach(entry.member, entry.worker, entry, entry.timeoutMs)
      memberEntries.get(entry.member)!.admission = admission
    },
    admit: (worker: Worker & { member: Id }, port: Port) => attach(worker.member, worker, port, worker.timeoutMs) }
}

async function deliver(state: State, id: Id, entry: Entry, signal: Scope, run: () => Effect) {
  state.team.observeRun(id, entry.generation)
  const slot = deferred<void>()
  entry.detachObserver = slot.resolve
  try { return await Promise.race([run(), slot.promise]) }
  finally {
    if (state.memberEntries.get(id) === entry) state.team.observeRun(id, entry.generation, signal)
  }
}

function runner(state: State, effects: Callbacks, ensure: ReturnType<typeof reservations>["ensure"]) {
  type Request = { id: Id; port: Port; action: Execute; entry: Entry }
  function drive({ action, port, entry, id }: Request, worker: Prepared, signal: Scope) {
    const observer = action.wake ? state.reportWake : state.reportWorker
    const active = effects.callerPort(worker, port)
    const { driveMember } = state
    if (!observer || action.wake) return driveMember(worker, active, signal, observer)
    return deliver(state, id, entry, signal, () => driveMember(worker, active, signal, observer))
  }
  async function send(request: Request, worker: Prepared, signal: Scope) {
    if (!await effects.startMail(request.id, signal)) return
    return await drive(request, worker, signal)
  }
  async function run(request: Request, worker: Prepared, signal: Scope) {
    if (request.action.send) return send(request, worker, signal)
    return drive(request, worker, signal)
  }
  async function start(request: Request, parent: Scope, timeout: number | undefined, admission?: Promise<void>) {
    const worker = await ensure(request.id)
    if (admission) await admission
    if (parent.aborted || state.closing.has(request.id)) return
    const scope = workerCallScope(parent, timeout)
    // The slot follows the run's settlement, including teardown of the worker deadline.
    // A synchronous throw from a caller port is also a rejection of run().
    return run(request, worker, scope.signal).finally(scope.dispose)
  }
  return async (request: Request, entry: Entry, signal: Scope, timeout: number | undefined) => {
    const { action, id } = request
    if (action.wake) {
      const name = state.capabilities.get(id)!.worker.name
      await effects.drainMail(name, effects.beginWake(id, signal))
    }
    let answer: unknown
    try {
      answer = action.setup
        ? await start(request, signal, timeout, entry.admission)
        : await run(request, entry.prepared!, signal)
    } catch (error) {
      if (!action.wake) throw error
      await effects.endWake(id, signal, true, error)
      return
    }
    if (action.wake) await effects.endWake(id, signal, false, answer)
  }
}

function forget(state: State, id: Id, entry: Entry) {
  if (state.memberEntries.get(id) === entry) state.memberEntries.delete(id)
}

function fail(state: State, id: Id, entry: Entry, error: unknown) {
  const failed = { closed: state.terminal !== undefined, current: state.memberEntries.get(id) === entry }
  try {
    if (plan<{ kind: "proceed" | "stop" }>({ failed }).kind === "proceed") {
      state.team.failStart(id, entry.generation, messageOf(error))
    }
  } catch { /* The original rejection is authoritative. */ }
  entry.response.reject(error)
}

type Waiters = Map<string, Set<Promise<void>>>
const observers = new WeakMap<object, Waiters>()

export function idleWait(state: object, wait: (name: string, signal?: Scope) => Promise<void>) {
  const members: Waiters = new Map()
  observers.set(state, members)
  return (name: string, signal?: Scope) => {
    const called = wait(name, signal)
    const pending = members.get(name) ?? new Set<Promise<void>>()
    members.set(name, pending)
    pending.add(called)
    const clear = () => {
      pending.delete(called)
      if (pending.size === 0) members.delete(name)
    }
    void called.then(clear, clear)
    return called
  }
}

// Observers of this generation get the idle notification before its settlement mail.
async function afterIdle(state: State, id: Id) {
  const worker = state.capabilities.get(id)?.worker
  const pending = worker && observers.get(state)?.get(worker.name)
  if (pending) await Promise.allSettled(pending)
  if (state.terminal === undefined) state.team.finishMail([])
}

function launches(state: State, effects: Callbacks, setup: ReturnType<typeof reservations>) {
  const execute = runner(state, effects, setup.ensure)
  async function launch(id: Id, entry: Entry, port: Port) {
    const { response, cancellation } = entry
    if (entry.previous) {
      try { await entry.previous.response.promise } catch { /* Replacement waits only for settlement. */ }
      entry.previous = undefined
    }
    let scope: ReturnType<typeof memberCallScope> | undefined
    try {
      const launch = { aborted: cancellation.signal.aborted, prepared: !!entry.prepared,
        wake: !!entry.wake, hosted: !!state.hosted }
      const action = plan<Execute | { kind: "stop" }>({ launch })
      if (action.kind === "stop") return response.resolve()
      const timeout = entry.remainingMs ?? (action.wake ? effects.wakeLimit() : entry.timeoutMs)
      scope = memberCallScope(cancellation, action.setup ? undefined : timeout)
      await execute({ id, port, action, entry }, entry, scope.signal, timeout)
      response.resolve()
      if (action.wake) await afterIdle(state, id)
    } catch (error) { fail(state, id, entry, error) }
    finally {
      scope?.dispose()
      forget(state, id, entry)
    }
  }
  function ready(id: Id) {
    const entry = state.memberEntries.get(id)
    const port = entry?.execute
    plan({ ready: { attached: entry !== undefined, started: !port } })
    entry!.execute = undefined
    void launch(id, entry!, port!)
  }
  function activate(id: Id) {
    setup.release(id)
    ready(id)
  }
  return { ready, activate, activateAll(ids?: Id[]) { for (const id of ids ?? []) activate(id) } }
}

function cancellations(state: State, effects: Callbacks) {
  const { memberEntries } = state
  async function drain(id: Id, reason: unknown) {
    const chain: Entry[] = []
    for (let entry = memberEntries.get(id); entry; entry = entry.previous) chain.push(entry)
    if (!chain.length) return
    const cancel = { started: chain.map(entry => entry.execute === undefined) }
    const { indices } = plan<{ kind: "release"; indices: number[] }>({ cancel })
    if (chain.some(entry => entry.detachObserver) && state.team.releaseDelivery(id)) {
      for (const entry of chain) entry.detachObserver?.()
    }
    for (const entry of chain) entry.cancellation.abort(reason)
    for (const index of indices) {
      const entry = chain[index]!
      entry.response.resolve()
      forget(state, id, entry)
    }
    await Promise.allSettled(chain.map(entry => entry.response.promise))
  }
  function cancel(id: Id, reason: unknown, close?: boolean) {
    const pending = drain(id, reason)
    return close ? pending.then(() => effects.endMember(id)) : pending
  }
  async function dispose(reason: unknown) {
    await Promise.all(Array.from(memberEntries.keys(), id => drain(id, reason)))
  }
  function expireInput(id: number) {
    memberEntries.get(id)?.cancellation.abort(workerDeadline())
  }
  return { cancel, dispose, expireInput }
}

export function workerDrives(state: State & Parameters<typeof mailDriver>[0],
  host: Omit<Callbacks, "startMail" | "drainMail">) {
  const effects = { ...host, ...mailDriver(state) }
  const setup = reservations(state, effects)
  return { ...effects, ...setup, ...launches(state, effects, setup), ...cancellations(state, effects) }
}
