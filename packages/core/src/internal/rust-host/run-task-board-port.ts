import { performLifecycleWave, type Wave, type Payload } from "./run-lifecycle-wave.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import type { JsonValue } from "../../primitives/index.ts"
import { teamError, type TeamFault } from "./run-team-error.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { CollaborationTaskBoard } from "../../agent/team/collaboration-board.ts"
import type { CreateCollaborationTask, UpdateCollaborationTask } from "../../agent/team/collaboration-types.ts"
import { runStamp } from "./run-engine-effects.ts"

type Reply<T> = { Ok: T } | { Err: TeamFault }

type TaskHook = { member: number; wave: Wave; payload: Payload }
type TaskCapability = { hooks: AdmissionCallbacks | undefined; conversationId: string; agentId?: string;
  agentType?: string }

export function taskBoardPort(
  send: (input: unknown) => unknown, closed: AbortSignal, capability: (member: number) => TaskCapability,
) {
  function command<T>({ kind, ...input }: { kind: string; [key: string]: unknown }): T {
    closed.throwIfAborted()
    const reply = send({ [kind]: input }) as Reply<T>
    if ("Ok" in reply) return deepFreeze(reply.Ok)
    throw teamError(reply.Err)
  }
  async function apply(actor: string, create: boolean, input: unknown, signal: AbortSignal) {
    signal?.throwIfAborted()
    const result = command<TaskHook | Record<string,
      JsonValue>>({ kind: "change", actor, create, input, stamp: runStamp() })
    if (!("wave" in result)) return result
    const { wave, member, payload } = result as TaskHook
    let reply
    try {
      const { hooks, ...identity } = capability(member)
      if (hooks === undefined) throw new Error("Missing task hook capability")
      reply = await performLifecycleWave(hooks.callbacks, {
        wave, payload: { ...identity, ...payload }, foreground: signal, background: hooks.signal,
        retain() { throw new Error("Unexpected task hook result handle") },
        completeBackground: hooks.completeBackground,
      })
      signal.throwIfAborted()
    } catch (error) {
      if (!closed.aborted) command({ kind: "settle" })
      throw error
    }
    return command<JsonValue>({ kind: "settle", reply })
  }
  let pending: Promise<JsonValue> | undefined
  function change(actor: string, create: boolean, input: unknown, signal = closed) {
    const perform = () => apply(actor, create, input, signal)
    const operation = pending === undefined ? perform() : pending.then(perform, perform)
    pending = operation
    const release = () => { if (pending === operation) pending = undefined }
    void operation.then(release, release)
    return operation
  }
  const board: CollaborationTaskBoard = Object.assign(Object.create(CollaborationTaskBoard.prototype), {
    snapshot: () => command({ kind: "snapshot" }),
    list: (input?: unknown) => command({ kind: "list", input }),
    create: (actor: string, input: CreateCollaborationTask, signal?: AbortSignal) => change(actor, true, input, signal),
    update: (actor: string, input: UpdateCollaborationTask, signal?: AbortSignal) => change(actor, false, input,
      signal),
  })
  return { command, board, change }
}
