import { History } from "../../agent/history/history.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import type { TurnEngine, SessionHistoryPort } from "./run-ports.ts"
import type { Publication, SessionRunPort } from "./run-commands.ts"
import { captureLifecycle, type ScopeMailbox } from "./run-lifecycle-wave.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { snapshotHooks } from "./run-turn-snapshot.ts"
import { callerHistorySnapshot, sharedRunHistory } from "./run-history-handle.ts"
import { openTurnInput } from "./run-turn-input.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runEffects } from "./run-engine-effects.ts"
import { decodeRunPublication } from "./run-engine-history-packet.ts"
import type { turnCatalog } from "./run-turn-policy.ts"
import type { Turn } from "./run-turn-port.ts"
import { configure, connect, prepare, resolveImages, bindImages, type Options, type Plan,
  type Pinned } from "./run-turn-prepare.ts"

type Ports = ReturnType<typeof turnCatalog>
type Runtime = ReturnType<typeof requireRustRuntime> & {
  AgentSessionEngine: new () => TurnEngine
  RunHistoryHandle: Parameters<typeof sharedRunHistory>[1]
}
type Admission = { error: { name: string; message: string } } | { args: [Plan] }

type Start = {
  options: Options
  ports: Ports
  packet: string
  pinned: Pinned
  host: Turn["host"]
  refuse(error: unknown, event: AgentRunEvent | null): Promise<void>
  deliver(turn: Turn, channel: SessionRunPort, release: (engine: TurnEngine) => void): Promise<void>
}

function binding(owner: History, plan: Plan, runtime: Runtime) {
  const { AgentSessionEngine: Engine, RunHistoryHandle } = runtime
  if (RunHistoryHandle !== undefined && typeof Engine?.prototype.startTurn === "function"
    && (plan.programs === undefined || typeof Engine.prototype.startProgramChild === "function")
    && owner instanceof History) {
    const history = sharedRunHistory(owner, RunHistoryHandle)
    if (history) return { Engine, history }
  }
  throw new TypeError(plan.execution.invalid)
}

function publish(turn: Turn, apply: () => string): Publication {
  const { ledger } = turn
  try {
    const packet = decodeRunPublication(apply())
    const { turnExit, failure, admissionFailure } = packet
    if (turnExit !== undefined || failure !== undefined || admissionFailure !== undefined) turn.releaseInput?.()
    if (ledger) {
      ledger.publish(packet)
      if (failure?.kind === "host-failure") ledger.fail(turn.effects.errors[failure.error], turn.scope.signal.aborted)
    }
    return packet
  } catch (error) {
    ledger?.fail(error, turn.scope.signal.aborted)
    throw error
  }
}

function channel(ports: Ports, turn: Turn, history: SessionHistoryPort, config: object) {
  const { engine, options, ledger } = turn
  const start: SessionRunPort["start"] = input => publish(turn, () => {
    const command = { ...input, retainMessages: true }
    const raw = engine.startTurn(JSON.stringify({ config, command, terminalOnly: ledger === undefined,
      responseBytes: options.maxModelResponseBytes }), history)
    turn.started = true
    turn.releaseInput = openTurnInput(options.history, engine)
    return raw
  })
  return ports.turnChannel(engine, start, ledger === undefined ? turn : apply => publish(turn, apply))
}

function reject(start: Start, reason: unknown) {
  const event = effectReceipt<AgentRunEvent | null | undefined>("turnRefusal", start.packet)
  if (event === undefined) throw reason
  return start.refuse(reason, event)
}

function release(engine: TurnEngine) {
  effectReceipt("releaseTurn", engine)
}

type Parent = NonNullable<Options["lifecycleScope"]>

// Receipt slots belong to the captured event list. Keep the owner's queue across invocations of that list.
const parents = new WeakMap<Parent, Map<string, ScopeMailbox>>()

function borrow(scope: Parent, events: NonNullable<Plan["attachedEvents"]>) {
  const key = events.join(",")
  const lists = parents.get(scope) ?? new Map<string, ScopeMailbox>()
  const owner = lists.get(key) ?? { signal: scope.signal, ready: undefined }
  lists.set(key, owner)
  parents.set(scope, lists)
  const pairs = events.map(event => [event, scope.registry.registrations(event)])
  return captureLifecycle(Object.fromEntries(pairs), owner)
}

function registration(options: Options, plan: Plan) {
  const { lifecycleScope: scope } = options
  if (scope && plan.attachedEvents) {
    const lifecycle = borrow(scope, plan.attachedEvents)
    return { lifecycle, identity: { conversationId: scope.identity.conversationId } }
  }
  const lifecycle = plan.execution.inline && options.lifecycleHooks !== undefined
    ? captureLifecycle(options.lifecycleHooks) : undefined
  return { lifecycle, identity: { conversationId: options.trace?.conversationId } }
}

function acquire(start: Start, plan: Plan, runtime: Runtime) {
  const { options, host } = start
  const { history, Engine } = binding(options.history, plan, runtime)
  const snapshot = callerHistorySnapshot(options.history)
  const hooks = snapshot === undefined ? options.hooks : snapshotHooks(options.hooks, snapshot)
  const { inline } = plan.execution
  const { lifecycle, identity } = registration(options, plan)
  const controller = new AbortController()
  const scope = runAbortScope(controller, options.signal)
  const turn = { host, inline, options, scope, controller, lifecycle, identity } as Turn
  return { turn, Engine, history, hooks, snapshot }
}

function open(start: Start, plan: Plan, state: ReturnType<typeof acquire>, retained: { resolving: boolean }) {
  const { turn, Engine, history, hooks, snapshot } = state
  const { options, pinned, ports } = start
  const prepared = prepare(options, plan, pinned, turn.scope.signal)
  retained.resolving = true
  const images = resolveImages(options)
  retained.resolving = false
  bindImages(prepared.config, images)
  configure(turn, plan, prepared, snapshot !== undefined)
  const engine = turn.engine = new Engine()
  if ("callerHistory" in history) effectReceipt("attachTurn", engine, history)
  const { slots, first } = connect(turn, options, plan, prepared)
  const effects = turn.effects = runEffects(options.registry, prepared.request, prepared.tools,
    options.accounting?.modelInvocation, turn.ledger?.record, { ...slots, hooks }, first)
  const { callerStores } = engine as TurnEngine & { callerStores?: { errors: unknown } }
  if (callerStores !== undefined) callerStores.errors = effects.errors
  turn.command.modelHost = effects.modelHost
  return channel(ports, turn, history, prepared.config)
}

export function openTurn(start: Start) {
  const runtime = requireRustRuntime() as Runtime
  const action = JSON.parse(runtime.admitPrograms(start.packet)) as Admission
  if ("error" in action) {
    const { name, message } = action.error
    return reject(start, name === "RangeError" ? new RangeError(message) : new TypeError(message))
  }
  const [plan] = action.args
  const state = acquire(start, plan, runtime)
  const retained = { resolving: false }
  const { turn } = state
  let session: SessionRunPort
  try { session = open(start, plan, state, retained) }
  catch (reason) {
    turn.scope.dispose()
    turn.lifecycle?.close()
    release(turn.engine)
    if (retained.resolving) return reject(start, reason)
    throw reason
  }
  return start.deliver(turn, session, release)
}
