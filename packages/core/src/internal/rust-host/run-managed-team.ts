import { performWire, trackHost, type WireAction } from "./host-executor.ts"
import { captureManaged, openManaged, type ManagedBinding } from "./run-team-admission.ts"
import { finishDelivery, sendMail, beginHostWait } from "./run-team-ports.ts"
import { membersView, messagesView, workersView, terminalView, timelineView, rejectedSpawnView, workerResult, type TerminalTeam } from "./run-team-views.ts"
import { wakePublication, type LocalWakesSinks } from "./run-team-publication.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import { memoryHost } from "./run-team-memory.ts"
import { captureTeamConfiguration, leadSessionOptions } from "./run-team-capture.ts"
import { teamBoard } from "./run-team-board.ts"
import { AgentTeam } from "../../agent/team/team.ts"
import type { ManagedAgentTeam } from "../../agent/team/managed.ts"
import type {
  ManagedAgentSpawnRequest, ManagedAgentTeamOptions, ManagedAgentWorker, ManagedAgentWorkerStatus,
} from "../../agent/team/managed-types.ts"
import type { AgentInput, AgentInvocationOptions } from "../../agent/define/session.ts"
import type { AgentTeamEvent, SendAgentMessageRequest, SendAgentMessageResult } from "../../agent/team/types.ts"
import type { TeamSnapshot } from "../../agent/team/team-timeline.ts"
import type { TeamProgressHostStopReason, TeamProgressState } from "../../agent/team/team-progress.ts"
import { waitDeadline } from "./run-team-limits.ts"
import { systemRandomId } from "../../platform/adapter.ts"
import { freezePacket } from "./freeze-packet.ts"
import { AgentSdkError } from "../../errors/index.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { runStamp } from "./run-engine-effects.ts"
import { captureWorkerSetup, setupManagedWorker, type ConfiguredWorker } from "./run-worker-setup.ts"
import { workerCallScope, workerAdmissionScope, controlScope } from "./run-team-scopes.ts"
import { linkedTeamEffects } from "./run-linked-team-effects.ts"
import { teamObservers } from "./run-team-observers.ts"
import { teamProgressEffects } from "./run-team-progress.ts"
import { leadSynthesis } from "./run-lead-synthesis.ts"
import { controlGrants, type Wait } from "./run-team-grants.ts"
import { attachTeamCatalog } from "./run-team-catalog.ts"
import { sessionHooks, attachTeamSession, cancelOwnedSession, exposeTeamSessionOptions } from "./run-engine-session.ts"
import { driveManagedMember } from "./drive-managed-member.ts"
import { teamMemberEffects } from "./run-team-member-effects.ts"
import { managedReceiver, receiverOptions } from "./run-team-receiver.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import { teamDeliveryConfig } from "./run-team-delivery-config.ts"
import { teamWaits, waitForEffect } from "./run-team-waits.ts"
import type { SharedStoreTool } from "./run-team-catalog.ts"
import { agentPolicy } from "./agent-policy.ts"
import { teamSessionPorts, type CallerMail, type LocalWakes, type MemberEffectTransport, type TeamEngine } from "./run-team-sessions.ts"


function initialize(
  owner: ManagedAgentTeam, receiver: ManagedAgentTeamOptions, { options, admission }: ReturnType<typeof captureManaged>,
  Engine: new () => TeamEngine, binding: ManagedBinding, shared: AgentTeam | undefined,
  previous: Pick<AgentTeam, "sendMessage" | "cancel"> | undefined,
  delivery: NonNullable<ReturnType<typeof teamDeliveryConfig>>,
) {
  const { closeTimeoutMs, leadName, customDelivery, customCancel, surface: surfaceLease } = binding
  const labels = queueBindings().facade
  const engine = new Engine()
  const { memory: memoryOptions, messageBoard: boardOptions } = options
  const memory = !binding.store
    ? undefined : memoryHost(engine, memoryOptions, boardOptions)
  const { leadInvocation: observeLead, reportWorker } = teamObservers(delivery, options, binding.observers)
  const effects = teamMemberEffects()
  const observers = new Set<(event: AgentTeamEvent) => void>()
  if (delivery.observer !== undefined) observers.add(delivery.observer)
  const progress = teamProgressEffects(engine, observers)
  function dispatchTimeline(event: AgentTeamEvent) {
    if (observers.size) dispatch(freezePacket(event))
  }
  function dispatch(event: AgentTeamEvent) {
    for (const observer of [...observers]) {
      try { observer(event) } catch (cause) {
        if (agentPolicy<string>("teamPortFacadeObserverFailure", { threw: true }) !== "continue") throw cause
      }
    }
  }
  const lead = options.lead.createSession(leadSessionOptions(options, binding))
  const setupCapabilities = captureWorkerSetup(options, lead, receiver)
  const holds = new Map<number, () => void>()
  function release(member: number) {
    holds.get(member)?.()
    holds.delete(member)
  }
  function activate(member: number) {
    release(member)
    effects.ready(member)
  }
  const { waitForSetups, publicWaitMember, waitForLocalEffect, interruptibleWait, steer } =
    teamWaits(ensureSetup, id => pendingFor(id), target => capabilities.get(target)?.worker.name)
  const team = teamSessionPorts(engine, activate,
    (worker, transport) => admitEffect(worker.member, worker, transport, worker.timeoutMs), effects.cancel, progress.perform,
    {
      persistence: memory?.persistence,
      timeline(events) { for (const event of events) dispatchTimeline(event) },
      wake: publishWakes,
      awaitSetup: waitForSetups,
    })
  const opened = runStamp()
  const teamId = binding.allocateId ? systemRandomId() : binding.teamId!
  const linked = linkedTeamEffects(engine, dispatch, { teamId, disposeTimeoutMs: delivery.disposeTimeoutMs })
  let leadInstructions = ""
  let allowed: readonly string[] | undefined
  attachTeamSession(lead, config => {
    const capture = captureTeamConfiguration(options, delivery, opened, lead, config,
      teamId, leadName, customDelivery, observers, admission, binding, setupCapabilities.guards)
    const port = team.configure(memory === undefined ? capture : { ...capture, ...memory.config })
    leadInstructions = port.instructions
    allowed = port.allowed
    return port
  })

  type MemberEffect = ReturnType<typeof effects.register>
  type Slot = {
    pending: MemberEffect
    worker: Pick<ManagedAgentWorker, "name" | "agentId" | "conversationId">
    transport: MemberEffectTransport
    timeoutMs: number | undefined
    prepared?: ConfiguredWorker
    setup?: Promise<ConfiguredWorker>
  }
  const capabilities = new Map<number, Slot>()
  const pendingFor = (member: number) => capabilities.get(member)?.pending
  const leadInvocation = (invocation?: AgentInvocationOptions) => observeLead(leadName, invocation)
  function wakeLead() {
    // An agent-end observer may still own the invocation after Rust has
    // published its terminal record. The join checks for queued mail again.
    if (agentPolicy<string>("teamPortFacadeLeadWake", { running: lead.isRunning, aborted: closed.signal.aborted }) === "skip") return
    const pending = lead.runPending(leadInvocation())
    synthesis.observeWake(pending)
    void pending.catch(() => undefined)
  }
  function publishWakes(update: LocalWakes) { wakePublication(update, wakeSinks) }
  const forget = (member: number) => { capabilities.delete(member) }
  const wakeSinks: LocalWakesSinks = {
    wakeLead, forget,
    deliver(mail, { wakeAfterMail }) {
      trackHost(deliveries, deliverMail(mail).then(() => { if (wakeAfterMail) wakeLead() }))
    },
    cancel: member => { void effects.cancel(member) },
    prepare: member => { void ensureSetup(member).catch(() => undefined) },
    activate({ member, generation }) {
      const capability = capabilities.get(member)
      if (capability === undefined) throw new Error(labels.followup)
      capability.pending = register(member, capability, generation)
    },
  }
  function register(member: number, slot: Omit<Slot, "pending">, generation?: number) {
    const { transport, timeoutMs, prepared } = slot
    const active = generation === undefined ? transport : transport.activate(generation)
    const drive = (worker: ConfiguredWorker, signal: AbortSignal) => driveManagedMember(
      lead, worker, active, signal, admission.observation, sessionTools, reportWorker)
    if (prepared) return effects.register(member, signal => drive(prepared, signal), timeoutMs, generation)
    return effects.register(member, async parent => {
      const worker = await ensureSetup(member)
      const scope = workerCallScope(parent, timeoutMs)
      try { return await drive(worker, scope.signal) }
      finally { scope.dispose() }
    }, undefined, generation)
  }
  function admitEffect(
    member: number, worker: Slot["worker"], transport: MemberEffectTransport, timeoutMs?: number,
  ) {
    const slot = { worker, transport, timeoutMs }
    capabilities.set(member, Object.assign(slot, { pending: register(member, slot) }))
  }

  function ensureSetup(member: number, caller?: AbortSignal): Promise<ConfiguredWorker> {
    const capability = capabilities.get(member)
    const parent = effects.scope(member)
    if (capability === undefined || parent === undefined) {
      throw new Error(labels.setup)
    }
    return capability.setup ??= prepareWorker(member, capability, workerAdmissionScope(parent, caller))
  }
  async function prepareWorker(member: number, capability: Slot, scope: ReturnType<typeof workerAdmissionScope>) {
    try {
      const prepared = await setupManagedWorker(team.workerSetup, member, setupCapabilities, scope.signal, capability.timeoutMs, reportWorker)
      capability.prepared = prepared
      capability.worker = prepared.worker
      return prepared
    } finally { scope.dispose() }
  }

  function runControl(
    member: number, tool: Parameters<typeof team.executeControl>[1], args: unknown,
    signal: AbortSignal, wait: Wait, full?: boolean,
  ) {
    const action = agentPolicy<WireAction>("teamPortControl", {
      member, tool, store: memory !== undefined, board: board !== undefined, closed: terminal !== undefined,
    })
    if (action.op === "throw") return Promise.reject(closed.signal.reason)
    const scope = controlScope(signal, closed.signal)
    const operation = performWire<ReturnType<typeof team.executeControl>>(action, {
      store: () => memory!.control(member, tool as SharedStoreTool, args, scope.signal),
      execute: (steer: boolean) => team.executeControl(member, tool, args, scope.signal, steer ? interruptibleWait(wait) : wait, full),
      change: (local: boolean, create: boolean) =>
        board!.change(local ? leadName : capabilities.get(member)!.worker.name, create, args, scope.signal),
    })
    controls.add(operation)
    return operation.finally(() => {
      controls.delete(operation)
      scope.dispose()
    })
  }

  function address(name: string) {
    return agentPolicy<"lead" | "worker">("teamPortFacadeAddress", { name, lead: leadName })
  }
  const { toolsFor, sessionTools, collaborationTools } = controlGrants(engine, name => {
    closed.signal.throwIfAborted()
    return address(name) === "lead" ? binding.lead : lookup(name).member
  }, waitForLocalEffect, publicWaitMember, runControl, id => capabilities.has(id), () => board?.parse)

  attachTeamCatalog(lead, () => terminal === undefined ? team.controlCatalog(binding.lead) : binding.emptyCatalog,
    (tool, args, signal) => runControl(binding.lead, tool, args, signal, waitForLocalEffect),
    allowed, progress)

  function subscribe(observer: (event: AgentTeamEvent) => void) {
    const action = agentPolicy<string>("teamPortFacadeObserve",
      [typeof observer === "function", observers.size === 0, false, false, terminal !== undefined])
    if (action === "enable") engine.progressObserver(true)
    observers.add(observer)
    return () => {
      const removed = observers.delete(observer)
      if (agentPolicy<string>("teamPortFacadeObserve", [true, observers.size === 0, true, removed, terminal !== undefined]) === "disable") engine.progressObserver(false)
    }
  }
  const synthesis = leadSynthesis(engine, lead, {
    async cancel(ids, reason) { await Promise.all(ids.map(id => effects.cancel(id, reason))) },
    ready: activate,
    forget,
    progress: progress.perform,
    leadInvocation,
    wakeLead,
    join: (pending, signal) => waitForEffect(pending, { signal }),
    async wait(ids, signal) {
      const pending = ids.map(id => {
        const effect = pendingFor(id)
        if (effect === undefined) throw new Error(labels.worker)
        return effect
      })
      await waitForEffect(Promise.allSettled(pending), { signal })
      if (deliveries.size !== 0) await waitForEffect(Promise.allSettled(deliveries), { signal })
    },
    publish(event) {
      dispatchTimeline(event)
    },
  })
  const closed = new AbortController()
  const board = binding.collaboration ? teamBoard(team.boardCommand, closed.signal, member => {
    if (member === binding.lead) return { hooks: sessionHooks(lead), conversationId: lead.conversationId }
    const capability = capabilities.get(member)
    if (capability === undefined) throw new Error(labels.closed)
    const { agentId, conversationId } = capability.worker
    return { hooks: capability.prepared?.catalog.lifecycle, conversationId, agentId, agentType: labels.workerType }
  }) : undefined
  let disposeTask: Promise<void> | undefined
  const controls = new Set<Promise<unknown>>()
  let terminal: TerminalTeam | undefined
  const workers = () => workersView(terminal === undefined ? team.workers() : binding.emptyView)
  function lookup(name: string) {
    const view = terminal === undefined ? team.workerAt(name) : null
    if (view === null) return agentPolicy<never>("teamPortFacadeError", ["worker", name])
    return view
  }
  const reserved = new WeakMap<SendAgentMessageRequest, SendAgentMessageResult>()
  const deliveries = new Set<Promise<void>>()
  async function deliverMail(mail: CallerMail[]) {
    const replies = await Promise.all(mail.map(async ({ ticket, from, target, message, receipt }) => {
      const request: SendAgentMessageRequest = { from, target, message, delivery: binding.delivery }
      reserved.set(request, receipt)
      try {
        await surface.sendMessage(request)
        return { ticket }
      } catch (error) {
        return { ticket, error: messageOf(error) }
      } finally {
        reserved.delete(request)
      }
    }))
    if (agentPolicy<string>("teamPortFacadeDelivery", [closed.signal.aborted]) === "discard") return []
    return team.finishMail(replies)
  }
  async function deliver(
    admission: ReturnType<typeof team.spawnLocal>, send: AgentTeam["sendMessage"], signal?: AbortSignal,
  ) {
    if (admission.delivery === undefined) return
    const { member, worker } = admission
    const message: SendAgentMessageRequest = {
      from: leadName, target: worker.name, message: worker.task, delivery: binding.delivery, ...(signal === undefined ? {} : { signal }),
    }
    reserved.set(message, admission.delivery)
    let accepted = false
    let dependency: CallerMail | null | undefined
    try {
      const sending = send.call(surface, message)
      await waitForEffect(sending, { signal: closed.signal })
      await sending
      signal?.throwIfAborted()
      closed.signal.throwIfAborted()
      accepted = true
    } finally {
      reserved.delete(message)
      if (terminal === undefined) {
        const reply = finishDelivery(engine, member, accepted)
        dependency = reply.dependency
        reply.timeline?.forEach(dispatchTimeline)
        switch (agentPolicy<string>("teamPortFacadeReply", [terminal !== undefined, reply.fault !== undefined, accepted])) {
          case "reject": throw new Error(reply.fault!.message)
          case "preserve": case "retired": case "continue": break
        }
      }
    }
    if (dependency != null) return (await deliverMail([dependency]))[0]
    return undefined
  }
  async function spawn(request: ManagedAgentSpawnRequest, signal?: AbortSignal): Promise<ManagedAgentWorker> {
    if (terminal?.rejection !== undefined) {
      const stamp = runStamp()
      const row = terminal.rejection
      const { event, next } = rejectedSpawnView(row, request, opened, stamp)
      terminal.rejection = { ...row, sequence: next }
      dispatch(event)
    }
    closed.signal.throwIfAborted()
    const send = surface.sendMessage
    const admission = team.spawnLocal(request, runStamp(), signal, send !== sendMessage)
    const { worker, member } = admission
    const { launch } = admission
    const attach = () => admitEffect(member, worker, admission, admission.timeoutMs)
    if (launch.registration === "immediate") attach()
    admission.timeline?.forEach(dispatchTimeline)
    if (launch.registration === "afterDelivery") {
      const failed = await deliver(admission, send, signal)
      if (failed !== undefined) return freezePacket(failed)
      closed.signal.throwIfAborted()
      attach()
    }
    if (launch.hold) {
      const until = new Promise<void>(resolve => holds.set(member, resolve))
      const done = () => release(member)
      void pendingFor(member)?.then(done, done)
      try { surface.markPending(worker.name, until) }
      catch (error) {
        await performWire(launch.hold, { close(unhold: boolean) {
          if (unhold) release(member)
          return closeWorker(worker.name, error)
        } })
        throw error
      }
    }
    const setup = launch.setup ? ensureSetup(member, signal) : undefined
    for (const ready of admission.ready) activate(ready)
    if (!setup) return freezePacket(worker)
    try { return freezePacket((await setup).worker) }
    catch (error) {
      if (agentPolicy<string>("teamPortFacadeCleanup", { aborted: signal?.aborted }) === "close") {
        await closeWorker(worker.name, signal!.reason)
      }
      throw error
    }
  }

  const closingMembers = new Map<number, { task?: Promise<void>; cancellation?: Promise<void> }>()
  async function cancelAndClose(member: number, reason?: unknown) {
    team.beginCloseWorker(member)
    await effects.cancel(member, reason)
    if (terminal !== undefined) return
    const ended = endMember(member)
    if (ended !== undefined) await ended
    switch (agentPolicy<string>("teamPortFacadeClose", [customCancel, terminal !== undefined])) {
      case "cancel": return team.cancelMember(member)
      case "close": return team.closeWorker(member)
      case "retired": return
    }
  }
  function closeMember(member: number, name: string, reason?: unknown) {
    const closing = closingMembers.get(member)
    if (closing?.task !== undefined) return closing.task
    const scope: { task?: Promise<void>; cancellation?: Promise<void> } = {}
    closingMembers.set(member, scope)
    scope.task = surface.cancel(name, reason).then(() =>
      scope.cancellation ??= cancelAndClose(member, reason)).then(() => {
      if (agentPolicy<string>("teamPortFacadeClose", [customCancel, terminal !== undefined]) === "cancel") {
        team.remove(member)
        forget(member)
      }
    }).finally(() => closingMembers.delete(member))
    return scope.task
  }
  function endMember(member: number) {
    const active = capabilities.get(member)
    const hooks = active?.prepared?.catalog.lifecycle
    if (active === undefined || hooks === undefined) return
    active.prepared!.catalog.lifecycle = undefined
    return endLifecycleEffect(active.transport.data(), hooks, labels.end, active.worker.conversationId)
  }
  async function closeWorker(name: string, reason?: unknown): Promise<ManagedAgentWorkerStatus> {
    const { member, worker } = lookup(name)
    const previous = worker.status
    await waitForEffect(closeMember(member, name, reason), { timeoutMs: closeTimeoutMs })
    return previous
  }

  const dispose = (reason?: unknown) => {
    if (disposeTask !== undefined) return disposeTask
    const { plan, publish } = team.beginDispose(reason != null)
    const cause = plan.reason === null ? reason : new Error(plan.reason)
    if (plan.stopProgress) progress.stop(labels.stopProgress)
    closed.abort(cause)
    const transport = linked.dispose(cause)
    const draining = effects.dispose(cause)
    const workers = plan.endMembers
      ? draining.then(() => Promise.allSettled(Array.from(capabilities.keys(), endMember))) : draining
    disposeTask = Promise.allSettled([transport, workers, lead.close(), synthesis.pending(), ...controls]).then(([link]) => {
      const packet = team.finishDispose()
      capabilities.clear()
      terminal = terminalView(packet)
      if (plan.propagate === "transport" && link.status === "rejected") throw link.reason
    })
    publish()
    return disposeTask
  }
  const run = (input: AgentInput, invocation?: AgentInvocationOptions) => {
    closed.signal.throwIfAborted()
    const observed = leadInvocation(invocation)
    const signal = observed?.signal
    const pending = synthesis.run(() => lead.run(input, observed), observed)
    if (signal === undefined || agentPolicy<string>("teamPortFacadeSignal", { progress: binding.progress, aborted: signal.aborted }) === "skip") return pending
    const halt = () => progress.stop(labels.abort)
    signal!.addEventListener("abort", halt, { once: true })
    return pending.finally(() => signal!.removeEventListener("abort", halt))
  }

  const members = () => membersView(terminal === undefined ? engine.membersView(linked.activity()) : binding.emptyView)
  const messages = () => messagesView(terminal === undefined ? team.mailboxView() : binding.emptyView)

  function snapshot(): TeamSnapshot {
    const stamp = runStamp()
    if (terminal === undefined) return freezePacket(JSON.parse(team.timelineSnapshot(stamp)) as TeamSnapshot)
    return timelineView(terminal.timeline, terminal.rejection, opened, stamp)
  }

  function memberAction(name: string) {
    return agentPolicy<WireAction>("teamPortMember", [name === leadName, linked.has(name)])
  }
  async function whenIdle(name: string, signal?: AbortSignal) {
    signal?.throwIfAborted()
    const action = memberAction(name)
    if (action.op === "callUser") {
      if (action.key === "lead") { await lead.whenIdle(signal); return }
      if (action.key === "hosted") return linked.whenIdle(name, signal)
    }
    const { member } = lookup(name)
    for (;;) {
      const current = pendingFor(member)
      await waitForEffect(current, { signal })
      if (agentPolicy<string>("teamPortFacadeIdle", current === pendingFor(member)) === "done") return
    }
  }
  async function sendMessage(input: SendAgentMessageRequest): Promise<SendAgentMessageResult> {
    const staged = reserved.get(input)
    if (staged !== undefined) return staged
    const { signal, ...request } = input
    closed.signal.throwIfAborted()
    signal?.throwIfAborted()
    const update = sendMail(engine, request)
    if ("kind" in update) return linked.send(update, signal)
    if (update.event !== undefined) dispatchTimeline(update.event)
    publishWakes(update)
    update.ready?.forEach(activate)
    return freezePacket(update.receipt)
  }
  const followup: AgentTeam["followup"] = (from, target, message, signal) =>
    sendMessage({ from, target, message, delivery: binding.followup, ...(signal === undefined ? {} : { signal }) })
  const actions = {
    id: teamId, dispose, members, snapshot, messages, whenIdle, subscribe, sendMessage, followup, toolsFor,
    markPending(name: string, until: Promise<void> | undefined) {
      const { member } = lookup(name)
      if (until === undefined) release(member)
    },
    wake(name: string) {
      if (address(name) === "lead") return wakeLead()
      const { member } = lookup(name)
      if (agentPolicy<string>("teamPortFacadeWake", [holds.has(member), capabilities.has(member)]) === "closed") throw new Error(labels.closed)
    },
    beginWait(sender: string, targets: readonly string[]) {
      closed.signal.throwIfAborted()
      let ticket = beginHostWait(engine, sender, targets)
      if (ticket === null) throw new AgentSdkError(labels.cycle, labels.cycleCode)
      return () => {
        if (agentPolicy<string>("teamPortFacadeTicket", [ticket !== null, terminal !== undefined]) === "finish") engine.finishHostWait(ticket!)
        ticket = null
      }
    },
    recordOutcome(...args: Parameters<AgentTeam["recordOutcome"]>) {
      closed.signal.throwIfAborted()
      team.recordMemberOutcome(args[0], args[1], args[2])
    },
    linkAgent: linked.linkAgent, attach: linked.attach,
    detach(name: string) {
      if (agentPolicy<string>("teamPortFacadeDetach", [terminal !== undefined, name === leadName]) === "reuse") {
        // The managed run has released its Rust handles. A caller may now
        // attach a fresh lead to this same public roster.
        reusable.set(surface, delivery)
        return
      }
      if (!linked.detach(name)) agentPolicy<never>("teamPortFacadeError", ["attached", name])
    },
    instructionsFor(name: string) {
      if (address(name) === "lead") return leadInstructions
      closed.signal.throwIfAborted()
      const peer = engine.peerInstructions(name)
      const route = agentPolicy<string>("teamPortFacadeInstructions", [false, peer !== undefined])
      if (route === "peer") return peer!
      return capabilities.get(lookup(name).member)?.transport.instructions ?? labels.emptyInstructions
    },
    async cancel(name: string, reason?: unknown) {
      await performWire<Promise<void> | undefined>(memberAction(name), {
        lead: () => cancelOwnedSession(lead, reason),
        hosted: () => linked.cancel(name, reason),
        worker() {
          const { member } = lookup(name)
          const scope = closingMembers.get(member)
          return scope === undefined ? effects.cancel(member, reason) : scope.cancellation ??= cancelAndClose(member, reason)
        },
      })
    },
  }
  const surface: AgentTeam = shared ?? Object.assign(Object.create(AgentTeam.prototype), actions)
  if (surfaceLease !== "install") {
    // Own methods shadow the control-plane prototype. Retire only our closures,
    // preserving any user replacements on a reused public roster.
    if (previous !== undefined) {
      const facts = Object.keys(actions).map(key => [key, Reflect.get(surface, key) === Reflect.get(previous, key)])
      for (const key of agentPolicy<string[]>("teamPortFacadeRebind", facts)) Reflect.set(surface, key, Reflect.get(actions, key))
    }
    ownedActions.set(surface, actions)
  } else managedReceiver(shared!, actions)
  if (surfaceLease === "create") Object.defineProperty(surface, "messageByteLimit", { value: binding.limit })
  exposeTeamSessionOptions(lead, {
    attach: linked.attach,
    instructionsFor: surface.instructionsFor,
    toolsFor: sessionTools,
  }, leadName, leadInstructions)
  const collaboration = board === undefined ? undefined : {
    board: board.board, toolsFor: collaborationTools, attach: linked.attach, instructionsFor: surface.instructionsFor,
    async send(sender: string, target: string, message: string, signal = closed.signal) {
      const member = address(sender) === "lead" ? binding.lead : lookup(sender).member
      return runControl(member, binding.mail, { target, message }, signal, waitForLocalEffect)
    },
    async whenMembersIdle(signal?: AbortSignal) {
      signal?.throwIfAborted()
      for (;;) {
        const pending = Array.from(capabilities.values(), slot => slot.pending)
        await waitForEffect(Promise.allSettled(pending), { signal })
        const completed = new Set(pending)
        if (agentPolicy<string>("teamPortFacadeIdle", Array.from(capabilities.values(), slot => completed.has(slot.pending))) === "done") return
      }
    },
    whenQuiet: synthesis.whenQuiet,
  }
  Object.assign(owner, { team: surface, lead, leadName, collaboration })

  return {
    run, spawn, closeWorker, dispose, workers, snapshot,
    async consolidateMemory(summarize: Parameters<ManagedAgentTeam["consolidateMemory"]>[0], signal?: AbortSignal) {
      if (!binding.memory) throw new Error(labels.memory)
      const scope = controlScope(signal ?? closed.signal, closed.signal)
      try { await memory!.consolidate(summarize, scope.signal) } finally { scope.dispose() }
    },
    async awaitWorker(name: string, options?: { timeoutMs?: number; signal?: AbortSignal }) {
      const wait = { ...options }
      const { member, worker, lease } = lookup(name)
      const pending = pendingFor(member)
      if (lease === "snapshot") {
        wait?.signal?.throwIfAborted()
        waitDeadline(wait)
        return worker.result === undefined ? undefined : freezePacket(worker.result)
      }
      await waitForEffect(pending, wait)
      const closing = closingMembers.get(member)?.cancellation
      if (closing !== undefined) await waitForEffect(closing, wait)
      return terminal !== undefined ? undefined : workerResult(team.readResult(member))
    },
    whenQuiet(signal?: AbortSignal): Promise<void> {
      const action = agentPolicy<WireAction>("teamPortQuiet", [disposeTask !== undefined, deliveries.size > 0])
      const begin = () => synthesis.whenQuiet(signal)
      return performWire<Promise<void>>(action, {
        begin, dispose: () => waitForEffect(disposeTask, { signal }),
        mail: () => waitForEffect(Promise.allSettled(deliveries), { signal }).then(begin),
      })
    },
    steer(text: string) {
      closed.signal.throwIfAborted()
      lead.inject(text)
      team.interruptLeadWait()
      steer()
      if (binding.progress) progress.stop(labels.steer)
      wakeLead()
      return labels.steered
    },
    progressUpdates(): TeamProgressState {
      return terminal?.progress ?? progress.view()
    },
    stopProgressUpdates(reason?: TeamProgressHostStopReason) {
      const action = agentPolicy<TeamProgressHostStopReason>("teamPortFacadeStop", { reason })
      if (terminal === undefined) progress.stop(action)
    },
    removeWorker(name: string) {
      const { member, active } = lookup(name)
      if (active) agentPolicy<never>("teamPortFacadeError", ["running", name])
      forget(member)
      team.remove(member)
    },
  }
}

const ownedActions = new WeakMap<AgentTeam, Pick<AgentTeam, "sendMessage" | "cancel">>()
const reusable = new WeakMap<AgentTeam, NonNullable<ReturnType<typeof teamDeliveryConfig>>>()
const managed = new WeakMap<ManagedAgentTeam, ReturnType<typeof initialize>>()

export function managedTeamGlue<T>(_family: string, args: readonly unknown[]): T {
  const [op, instance] = args
  const owner = instance as ManagedAgentTeam
  if (op === "init") {
    const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
      TeamSessionEngine?: new () => TeamEngine;
    }
    const source = args[2] as ManagedAgentTeamOptions
    const captured = captureManaged(source)
    const { options } = captured
    const team = options?.team
    const shared = team instanceof AgentTeam ? team : undefined
    const previous = shared === undefined ? undefined : ownedActions.get(shared)
    const delivery = shared === undefined ? teamDeliveryConfig(team) : reusable.get(shared) ?? receiverOptions(shared)
    const plan = openManaged(options, delivery, shared, previous, AgentTeam.prototype, binding.TeamSessionEngine !== undefined)
    managed.set(owner, initialize(owner, source, captured, binding.TeamSessionEngine!, plan, shared, previous, delivery!))
    if (shared !== undefined) reusable.delete(shared)
    return undefined as T
  }
  const host = managed.get(owner)
  if (host === undefined) throw new TypeError(queueBindings().facade.invalid)
  if (typeof op !== "string" || !Object.hasOwn(host, op)) throw new TypeError(queueBindings().facade.command)
  const command = host[op as keyof typeof host] as (...args: unknown[]) => unknown
  return command(...args.slice(2)) as T
}
