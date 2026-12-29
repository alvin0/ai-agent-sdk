import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionOptions, AgentInvocationOptions } from "../../agent/define/session-contract.ts"
import { AgentMemory } from "../../agent/memory/memory.ts"
import { History } from "../../agent/history/history.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { admitInvocation, capturedInputs, operationExtras, type Grant } from "./run-engine.ts"
import { sharedMemory } from "./run-engine-memory.ts"
import { sharedRunHistory } from "./run-history-handle.ts"
import { beginSession } from "./session-opening.ts"
import { closed, historyExposed, memoryExposed, observerRuns, standing, states } from "./run-engine-session.ts"
import type { SessionState } from "./run-leases.ts"
import { hostError, profileFacts, sessionDiagnostics, sessionProfile } from "./session-bindings.ts"

type Runtime = ReturnType<typeof requireRustRuntime> & {
  AgentSessionEngine: import("./session-transport.ts").EngineBinding["engine"]
  RunHistoryHandle: Parameters<typeof sharedRunHistory>[1]
  RunMemoryHandle: Parameters<typeof sharedMemory>[1]
}
type Config = { ownedMemoryStore?: unknown; lifecycleTracker?: unknown; oneShot?: boolean }
interface Operation {
  owner: AgentSession
  state: SessionState | undefined
  options: AgentSessionOptions
  method: string
  config: Config | undefined
  instructions: unknown
}

// A permit is a Rust grant keyed by its inputs. Never retain an invocation or a caller's signal.
interface Permit {
  options: AgentSessionOptions
  history: History
  method: string
  grant: Grant
  lease: ReturnType<typeof leaseKey>
}
const permits = new WeakMap<SessionState, Permit>()

function leaseKey(state: SessionState) {
  const { team, bound, tracking, externalTeamInstructions, lifecycle, hasSkills, pendingSkills } = state
  return { team: !!team, bound: !!bound, tracking: tracking !== undefined, external: !!externalTeamInstructions,
    lifecycle: !!lifecycle, hasSkills, pending: pendingSkills !== undefined }
}

function matchesLease(prior: Permit["lease"], state: SessionState) {
  const key = leaseKey(state)
  return prior.team === key.team && prior.bound === key.bound && prior.tracking === key.tracking
    && prior.external === key.external && prior.lifecycle === key.lifecycle
    && prior.hasSkills === key.hasSkills && prior.pending === key.pending
}

export function opening(owner: AgentSession, sharedHistory: boolean, memoryIdentity: boolean,
  restored: boolean, team?: object) {
  const { options } = owner
  const attachment = {
    history: options.history !== undefined, memory: options.memory !== undefined,
    historyExposed: historyExposed.has(owner), memoryExposed: memoryExposed.has(owner),
    sharedHistory, memoryIdentity, memoryInstance: options.memory instanceof AgentMemory,
    retention: options.imageRetention !== undefined, restored,
  }
  return { profile: profileFacts(owner.definition, owner.options), attachment, team }
}

function permit({ owner, state, config, instructions, options, method }: Operation) {
  if (config !== undefined || instructions !== undefined || !state) return
  const prior = permits.get(state)
  if (prior?.options !== options || prior.method !== method) return
  if (!matchesLease(prior.lease, state)) return
  if (!standing(owner, state) && prior.history === owner.currentHistory) return prior.grant
  return undefined
}

function lifecycle(options: AgentSessionOptions, hooks: boolean) {
  if (!hooks) return "inactive"
  return options.onEvent == null ? "hooks" : "observedHooks"
}

function lifecycleFacts({ state, owner, config, instructions, options }: Operation,
  inputs: ReturnType<typeof capturedInputs>) {
  return {
    observer: observerRuns.has(owner),
    external: state ? state.externalTeamInstructions === true : inputs.team !== undefined,
    overlay: instructions !== undefined, storage: config?.ownedMemoryStore !== undefined, bound: state?.bound === true,
    tracker: config?.lifecycleTracker !== undefined, tracking: state?.tracking !== undefined,
    oneShot: config?.oneShot === true,
    pending: state?.pendingSkills !== undefined, skills: state?.hasSkills,
    lifecycle: lifecycle(options, state ? !!state.lifecycle : inputs.lifecycleHooks !== undefined),
  }
}

function lease(operation: Operation) {
  const { state, owner, options, config, method } = operation
  const inputs = capturedInputs(options)
  const history = owner.currentHistory === options.history
  const memoryInstance = options.memory instanceof AgentMemory
  const memoryIdentity = !state && memoryInstance && options.memory === owner.memory
  const { definition } = owner
  const facts = {
    closed: closed.has(owner), foreign: !(owner.currentHistory instanceof History), existing: !!state,
    sealed: state?.sealed, running: owner.isRunning, trace: inputs.traceId !== undefined,
    open: state ? undefined : opening(owner, history, memoryIdentity, false),
    memoryInstance, memoryIdentity, history, runtime: config !== undefined,
    stream: method === "stream", compact: method === "compact", inject: method === "inject",
    team: state?.team, active: state?.active !== undefined, ...lifecycleFacts(operation, inputs),
  }
  return { definition, facts }
}

function busyError(owner: AgentSession, busy: NonNullable<Grant["busy"]>) {
  if (typeof busy !== "string") return hostError(busy)
  return hostError(busy === "compact" ? sessionDiagnostics().compact : sessionProfile(owner).busy)
}

function openState({ owner, state, options }: Operation, grant: Grant, runtime: Runtime) {
  const memory = grant.memory ? sharedMemory(options.memory as AgentMemory, runtime.RunMemoryHandle) : undefined
  if (grant.memory && !memory) return
  const history = grant.history ? sharedRunHistory(owner.currentHistory, runtime.RunHistoryHandle) : undefined
  if (grant.history && !history) return
  return state ?? beginSession(owner, grant.open!, { engine: runtime.AgentSessionEngine, memory, history })
}

function remember({ owner, options, method }: Operation, state: SessionState, grant: Grant) {
  if (!Object.isFrozen(options)) return
  permits.set(state, { options, method, grant, lease: leaseKey(state), history: owner.currentHistory })
}

function reusable(extras: ReturnType<typeof operationExtras>) {
  return !extras.dynamic && !extras.keys.length
}

export function enterSession(owner: AgentSession, input: AgentInvocationOptions, method: string, config?: Config,
  instructions?: unknown) {
  const current = states.get(owner)
  const options = current?.managedConfiguration ?? owner.options
  const operation = { owner, state: current, options, method, config, instructions }
  const prior = permit(operation)
  const extras = prior && operationExtras(options, input)
  if (prior && reusable(extras!)) {
    return { grant: prior, invocation: Object.freeze({}), state: current }
  }
  const { definition, facts } = lease(operation)
  const runtime = requireRustRuntime() as Runtime
  const entry = admitInvocation(definition, options, input, runtime, facts, extras)
  if (!entry) return
  const { grant } = entry
  if (grant.busy) return { denial: busyError(owner, grant.busy) }
  const state = openState(operation, grant, runtime)
  if (!state) return
  if (grant.reusable) remember(operation, state, grant)
  return { ...entry, state }
}
