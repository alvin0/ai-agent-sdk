import { AgentMemory } from "../../agent/memory/memory.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionSnapshot } from "../../agent/define/session-contract.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { sessionActivationSnapshot } from "./agent-session-hooks.ts"
import { callerMemory } from "./run-engine-memory.ts"
import { flow, states } from "./run-engine-session.ts"
import { callerJournal } from "./run-history-handle.ts"
import type { SessionState } from "./run-leases.ts"
import { sessionBinding } from "./session-bindings.ts"

function activatedSkills(owner: AgentSession, state: SessionState) {
  const skillCatalog = state.hasSkills ? owner.skills : undefined
  const pendingSkillActivations = state.pendingSkills
  if (skillCatalog === undefined && pendingSkillActivations === undefined) return
  return sessionActivationSnapshot({ skillCatalog, pendingSkillActivations })
}

function decode(owner: AgentSession, state: SessionState, encoded: string): AgentSessionSnapshot {
  const contents = JSON.parse(encoded) as Record<string, unknown>
  const { history, memory, memoryBindingId } = state
  if (history && callerJournal(history)) contents.history = history.snapshot()
  if (memory && callerMemory(memory)) contents.memory = memory.snapshot()
  const activated = activatedSkills(owner, state)
  const { version, skills } = sessionBinding<{ version: number; skills: boolean }>({
    snapshot: { activated: activated?.length },
  })
  const extra = {}
  if (memoryBindingId !== undefined) Object.assign(extra, { memoryBindingId })
  if (skills) Object.assign(extra, { skills: { activated } })
  return deepFreeze({ version, conversationId: owner.conversationId, agentId: owner.definition.id, ...contents,
    ...extra }) as AgentSessionSnapshot
}

export function retainedCheckpoint(owner: AgentSession, state: SessionState) {
  if (typeof state.checkpoint === "string") state.checkpoint = decode(owner, state, state.checkpoint)
  return state.checkpoint
}

export function detachedMemory(owner: AgentSession, state: SessionState) {
  const checkpoint = retainedCheckpoint(owner, state)
  if (checkpoint === undefined) return
  return state.closedMemory ??= AgentMemory.fromSnapshot(checkpoint.memory, owner.definition.memory)
}

type MemoryStore = { snapshot(): unknown }
type RetainedStores = { sharedMemory?: boolean; memory?: MemoryStore; closedMemory?: MemoryStore }

/** Read the selected store before copying the checkpoint, then take its live snapshot. */
export function retainedSnapshot<T extends object>(stores: RetainedStores, prior: T): Readonly<T> {
  const store = stores.sharedMemory ? stores.memory : stores.closedMemory
  const snapshot = { ...prior }
  const memory = store?.snapshot()
  if (memory != null) Object.assign(snapshot, { memory })
  return Object.freeze(snapshot)
}

export function experimentalSessionSnapshot(owner: AgentSession): AgentSessionSnapshot | undefined {
  const state = states.get(owner)
  if (!state) return
  const prior = retainedCheckpoint(owner, state)
  if (prior !== undefined) return retainedSnapshot(state, prior)
  if (state.active) flow("reachHistory", state)
  return decode(owner, state, state.engine.checkpoint())
}
