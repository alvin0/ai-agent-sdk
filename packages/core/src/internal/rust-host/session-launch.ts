import { prepare } from "./session-prepare.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentInput, AgentInvocationOptions, AgentResponse } from "../../agent/define/session-contract.ts"
import type { RuntimeSessionConfiguration, RuntimeSessionRunHandle } from "./agent-session-runtime-binding.ts"
import type { RunEventsHandle } from "./run-ports.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { memberIdentity, runTraceId, runSpanId } from "./run-entropy.ts"
import { consumeWithObserver } from "./run-engine-observer.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { streamDelivery } from "./run-engine-stream.ts"
import { enterSession } from "./session-admission.ts"
import { hostError, sessionBinding, sessionProfile, type Diagnostic } from "./session-bindings.ts"
import { expireReleaseActive, type SessionState } from "./run-leases.ts"
import { finishDrive } from "./drive-frame.ts"
import { closed } from "./run-engine-session.ts"
import { capturedInputs, type Grant } from "./run-engine.ts"

type Ready = Parameters<SessionState["drive"]>
type Delivery = ReturnType<typeof streamDelivery>
type Profile = ReturnType<typeof sessionProfile>
type Tracker = NonNullable<SessionState["tracking"]>["tracker"]
type Configuration = RuntimeSessionConfiguration & { lifecycleTracker?: Tracker }

export interface SessionDrive {
  readonly owner: AgentSession
  readonly input: AgentInput | undefined
  readonly grant: Grant
  readonly state: SessionState
  readonly invocation: AgentInvocationOptions
  readonly configuration: Configuration | undefined
  readonly instructions: string | undefined
  effects?: import("./run-commands.ts").RunEffects
  runId?: string
  scope?: ReturnType<typeof runAbortScope>
  stream?: ReturnType<typeof streamSlots>
}

function admit(owner: AgentSession, input: AgentInput | undefined, invocation: AgentInvocationOptions,
  method: "run" | "stream", configuration?: Configuration, instructions?: string): SessionDrive | { denial: Error } {
  const entry = enterSession(owner, invocation, method, configuration, instructions)
  if (!entry) return { denial: hostError(sessionBinding<Diagnostic>({ denial: { closed: closed.has(owner) } })) }
  if (entry.denial) return { denial: entry.denial }
  return { ...entry, owner, input, configuration, instructions, state: entry.state! }
}

function notify(owner: AgentSession, signal: AbortSignal) {
  const { notification } = sessionProfile(owner)
  if (notification === null) return
  try {
    capturedInputs(owner.options).team?.team.observeInvocation?.(notification, signal)
  } catch {
    // An optional notification cannot change a launch that already owns the session.
  }
}

function track(drive: SessionDrive, controller: AbortController, running: Promise<AgentResponse>) {
  const scope = drive.scope!
  const done = drive.invocation.signal === undefined ? running : running.finally(scope.dispose)
  drive.state.active = { controller, done }
  notify(drive.owner, scope.signal)
  return done
}

function finish(drive: SessionDrive, run: () => ReturnType<SessionState["drive"]>) {
  return finishDrive(drive.owner, drive.state, drive.effects!, drive.scope!.signal, drive.grant.run.success, run,
    drive.stream?.settled)
}

// Keep the adoption step. The plain path prepares on the first reaction, then adopts the terminal promise.
async function adopt(drive: SessionDrive) {
  let args: Ready
  try {
    args = prepare(drive)
  } catch (error) {
    expireReleaseActive(drive.state)
    throw error
  }
  // The caller observes queued work and a concurrent busy rejection before the first hook.
  await Promise.resolve()
  return finish(drive, () => drive.state.drive(...args))
}

function deferred(drive: SessionDrive) {
  return Promise.resolve().then(() => {
    drive.runId ??= runTraceId()
    return adopt(drive)
  })
}

export function experimentalSessionRun(owner: AgentSession, input: AgentInput | undefined,
  invocation: AgentInvocationOptions): Promise<AgentResponse> {
  const drive = admit(owner, input, invocation, "run")
  if ("denial" in drive) return Promise.reject(drive.denial)
  if (drive.grant.run.launch.key === "observe") {
    const observer = drive.invocation.onEvent ?? owner.options.onEvent
    return consumeWithObserver(stream(drive, true, false), observer!, sessionProfile(owner).observerTimeout, drive)
  }
  const controller = new AbortController()
  drive.scope = runAbortScope(controller, drive.invocation.signal)
  return track(drive, controller, deferred(drive))
}

type Events = new (count: number, bytes: number) => RunEventsHandle

function allocateEvents({ maxEvents, maxBytes }: Profile, grant: Grant): RunEventsHandle {
  if (grant.independent) {
    const { RunEventsHandle } = requireRustRuntime() as unknown as { RunEventsHandle: Events }
    return new RunEventsHandle(maxEvents, maxBytes)
  }
  return { attached: { maxEvents, maxBytes, drained: true }, take: () => "", close() {} }
}

function streamIdentity(profile: Profile, owner: AgentSession) {
  if (profile.bindings.streamIdentity === "fresh") return memberIdentity()
  return { firstModel: undefined, runId: runTraceId(), traceId: capturedInputs(owner.options).traceId,
    reportTraceId: runTraceId(), parentSpanId: runSpanId() }
}

function register(drive: SessionDrive, tracker: Tracker | undefined, runId: string, delivery: Delivery) {
  const { owner, grant, state, configuration } = drive
  if (grant.run.tracker === "register") {
    const reference = typeof WeakRef === "function" ? new WeakRef(owner)
      : { deref: () => owner } as WeakRef<AgentSession>
    tracker!.add(owner, reference)
    state.tracking = { tracker: tracker!, reference }
  }
  state.lifecycleRun = { runId, oneShot: configuration?.oneShot === true, publish: delivery.closingEvent }
}

function streamSlots(events: RunEventsHandle | undefined, sealing: AbortSignal | undefined,
  { traceId, reportTraceId, parentSpanId, firstModel }: ReturnType<typeof streamIdentity>,
  { notify, notifyProgram, settled, sourceSnapshots }: Delivery) {
  return { events, sealing, traceId, reportTraceId, parentSpanId, firstModel, notify, notifyProgram,
    settled, sourceSnapshots }
}

function stream(drive: SessionDrive, observed: boolean, silent: boolean) {
  const { owner, configuration, grant } = drive
  const controller = new AbortController()
  const profile = sessionProfile(owner)
  const events = allocateEvents(profile, grant)
  const sealing = configuration === undefined ? undefined : new AbortController()
  const delivery = streamDelivery(events, controller, sealing, configuration?.prepareTools !== undefined,
    grant.track, observed)
  const tracker = configuration?.lifecycleTracker
  const ids = streamIdentity(profile, owner)
  drive.scope = runAbortScope(controller, drive.invocation.signal)
  if (grant.track) register(drive, tracker, ids.runId, delivery)
  drive.stream = streamSlots(silent ? undefined : events, sealing?.signal, ids, delivery)
  drive.runId = ids.runId
  return expose(drive, profile, controller, delivery)
}

function expose(drive: SessionDrive, profile: Profile, controller: AbortController, delivery: Delivery) {
  const { state } = drive
  let running: Promise<AgentResponse>
  let traceId: string
  if (state.openObserved && profile.opening === "synchronous") {
    const [command, effects, publish, events] = prepare(drive)
    const opened = state.openObserved(command, effects, publish, events!)
    traceId = opened.traceId
    running = Promise.resolve().then(() => finish(drive, opened.run))
  } else {
    traceId = drive.stream!.reportTraceId
    running = deferred(drive)
  }
  const done = track(drive, controller, running)
  return delivery.expose(drive.runId!, traceId, done)
}

export function streamOwnedRuntimeSession(owner: AgentSession, input: AgentInput | undefined,
  invocation: AgentInvocationOptions & { silentRuntimeRun?: boolean },
  configuration: RuntimeSessionConfiguration | undefined, additionalInstructions?: string) {
  if (owner.definition === undefined) return
  const silent = !!invocation.silentRuntimeRun
  const drive = admit(owner, input, invocation, "stream", configuration, additionalInstructions)
  if ("denial" in drive) throw drive.denial
  // A lead shares the event queue cadence of a previously accepted wake.
  return stream(drive, false, silent && capturedInputs(owner.options).team === undefined)
}

export function experimentalSessionStream(owner: AgentSession, input: AgentInput | undefined,
  invocation: AgentInvocationOptions = {}, additionalInstructions?: string,
  configuration?: RuntimeSessionConfiguration): RuntimeSessionRunHandle {
  const drive = admit(owner, input, invocation, "stream", configuration, additionalInstructions)
  if ("denial" in drive) throw drive.denial
  return stream(drive, false, false)
}
