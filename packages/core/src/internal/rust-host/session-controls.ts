import { retireMailbox } from "./run-lifecycle-wave.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentInput, AgentSessionSnapshot } from "../../agent/define/session-contract.ts"
import { History } from "../../agent/history/history.ts"
import { AgentMemory } from "../../agent/memory/memory.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import { systemRandomId } from "../../platform/adapter.ts"
import { agentPolicy } from "./agent-policy.ts"
import { sessionActivationSnapshot } from "./agent-session-hooks.ts"
import { SessionIdleState } from "./agent-session-idle-state.ts"
import { SessionInputState } from "./agent-session-input-state.ts"
import { runtimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import { sessionBinding } from "./session-bindings.ts"

interface Receiver {
  owner: AgentSession
  active: boolean
  currentMemory: AgentMemory
  pendingSkillActivations: readonly unknown[]
  inputState?: SessionInputState
  idleState?: SessionIdleState
  configureCompactor(): void
}

function input(host: Receiver) {
  return host.inputState ??= new SessionInputState({
    history: () => host.owner.currentHistory,
    historyLimits: () => host.owner.options.historyLimits,
    isRunning: () => host.active,
  })
}

const ignore = () => {}

function observeLifecycle(this: Receiver, event: AgentRunEvent) {
  Promise.resolve().then(() => this.owner.options.onEvent?.(event)).catch(ignore)
}

function end(host: Receiver, reason: "reset" | "close") {
  const { lifecycle } = host.owner
  const scope = lifecycle.registry === undefined ? undefined
    : lifecycle.createScope(new AbortController().signal, observeLifecycle.bind(host))
  const pending = lifecycle.end(reason, scope)
  retireMailbox(lifecycle.registry, pending)
  return pending
}

// Read the inputs in capture order. The legacy input state also includes queued messages.
function snapshot(this: Receiver): AgentSessionSnapshot {
  const { owner } = this
  const activated = sessionActivationSnapshot(this)
  const history = input(this).snapshotHistory()
  const memoryBindingId = runtimeSessionConfiguration(owner)?.memoryBindingId
  const conversationId = owner.currentConversationId
  const agentId = owner.definition.id
  const memory = this.currentMemory.snapshot()
  const { version, skills } = sessionBinding<{ version: 1; skills: boolean }>({
    snapshot: { activated: activated.length },
  })
  return Object.freeze({
    version, conversationId, agentId, history, memory,
    ...memoryBindingId === undefined ? {} : { memoryBindingId },
    ...skills ? { skills: Object.freeze({ activated }) } : {},
  })
}

function clearSkills(host: Receiver) {
  host.pendingSkillActivations = Object.freeze([])
  host.owner.skills?.clearActivations()
}

function resetRetention(owner: AgentSession) {
  if (owner.options.imageRetention !== undefined) {
    owner.currentHistory.configureImageRetention(owner.options.imageRetention)
  }
}

function resetStep(host: Receiver, step: string) {
  const { owner } = host
  switch (step) {
    case "end": end(host, "reset").catch(ignore); break
    case "conversation": owner.currentConversationId = systemRandomId(); break
    case "history": owner.currentHistory = new History(owner.options.historyLimits); break
    case "imageRetention": resetRetention(owner); break
    case "memory": host.currentMemory = new AgentMemory(owner.definition.memory.seed, owner.definition.memory); break
    case "input": host.inputState?.reset(); break
    case "skills": clearSkills(host); break
    case "compactor": host.configureCompactor()
  }
}

// The admission policy is pure over these two fields. Cache only successful receipts.
// A rejected operation must construct its own error each time.
const admitted = new Map<"close" | "reset", boolean>()

function admit(name: "close" | "reset", active: boolean) {
  if (admitted.get(name) === active) return
  agentPolicy("sessionAdmit", { name, active })
  admitted.set(name, active)
}

function reset(this: Receiver) {
  admit("reset", this.active)
  this.owner.lifecycle.assertOpen()
  const registry = this.owner.lifecycle.registry !== undefined
  for (const step of agentPolicy<string[]>("sessionReset", { registry })) resetStep(this, step)
}

export const sessionControls = {
  snapshot, reset, observeLifecycle,
  async close(this: Receiver) {
    admit("close", this.active)
    return end(this, "close")
  },
  inject(this: Receiver, value: AgentInput) {
    this.owner.lifecycle.assertOpen()
    return input(this).inject(value)
  },
  observeRoundBoundary(this: Receiver, event: AgentRunEvent) { input(this).observeRoundBoundary(event) },
  drainInjections(this: Receiver) { input(this).drainInjections() },
  hasUnansweredInput(this: Receiver) { return input(this).hasUnansweredInput() },
  lastOutcome(this: Receiver) { return input(this).lastOutcome() },
  whenIdle(this: Receiver, signal?: AbortSignal) {
    const idle = this.idleState ??= new SessionIdleState(() => this.active)
    return idle.whenIdle(signal)
  },
}
