import { teamError, type TeamFault } from "./run-team-error.ts"
import type { SharedStoreTool } from "./run-team-catalog.ts"
import type { SessionCommand } from "./run-commands.ts"
import type { ManagedTeamMemoryOptions, ManagedMessageBoardOptions } from "../../agent/team/managed-types.ts"
import { CLOSED_RUNTIME_LOGGER } from "../../logging/types.ts"
import { runStamp } from "./run-engine-model.ts"
import { performMemoryStore, type MemoryStoreRequest } from "./run-memory-store-effect.ts"
import type { ToolReply } from "./run-engine-tools.ts"
import type { TeamEngine } from "./run-ports.ts"

export type MemoryCall = {
  action: "tool"; member: number; tool: SharedStoreTool; arguments: string; at: string
}
type Result = ToolReply & { error?: TeamFault }
type Step = { request: MemoryStoreRequest; board?: true } | { result: Result }

function capture(options: ManagedTeamMemoryOptions | ManagedMessageBoardOptions) {
  const { binding, ...limits } = options
  const store = binding?.store
  const config = { ...limits, binding: binding && {
    store: { kind: store?.kind, apiVersion: store?.apiVersion, load: typeof store?.load, commit: typeof store?.commit },
    bindingId: binding.bindingId, requirement: binding.requirement, scope: binding.scope,
  } }
  return { store, config }
}

/** Forward the store selected by Rust. Never hold the coordinator lock across a host promise. */
export function storePort(engine: TeamEngine, options?: ManagedTeamMemoryOptions,
  messageBoard?: ManagedMessageBoardOptions) {
  const memory = options === undefined ? undefined : capture(options)
  const board = messageBoard === undefined ? undefined : capture(messageBoard)
  const config = { memory: memory?.config, messageBoard: board?.config }
  const step = (command: unknown) => JSON.parse(engine.teamMemory(JSON.stringify(command))) as Step
  let tail = Promise.resolve()
  function execute(command: Omit<MemoryCall,
    "arguments"> & { arguments: string | undefined } | { action: "open" | "snapshot" }, signal: AbortSignal) {
    const pending = tail.then(async () => {
      signal.throwIfAborted()
      let next = step(command)
      while ("request" in next) {
        const receipt = await performMemoryStore(next.request, (next.board ? board : memory)!.store!, signal,
          CLOSED_RUNTIME_LOGGER)
        next = step({ action: "receipt", board: next.board, id: receipt.id, result: receipt.result })
      }
      return next.result
    })
    tail = pending.then(() => {}, () => {})
    return pending
  }
  function unwrap(result: Result) {
    if (result.error) throw teamError(result.error)
    return result.value!
  }
  type Submit = (command: SessionCommand) => void
  type Fail = (error: unknown) => void
  const open = (signal: AbortSignal) => execute({ action: "open" }, signal).then(unwrap)
  const persistence = memory?.store === undefined && board?.store === undefined ? undefined : {
    start(command: Extract<SessionCommand, { kind: "start" }>, signal: AbortSignal, submit: Submit, fail: Fail) {
      void open(signal).then(() => submit(command), fail)
    },
    resume(call: MemoryCall, id: number, signal: AbortSignal, submit: Submit, fail: Fail) {
      void execute(call, signal).then(result => submit({
        kind: "resume", input: { replies: [{ kind: "tool", id, result }], stamp: runStamp() },
      }), fail)
    },
  }
  function invoke(member: number, tool: MemoryCall["tool"], args: unknown, signal: AbortSignal) {
    return execute({ action: "tool", member, tool, arguments: args == null ? undefined : JSON.stringify(args),
      at: runStamp().at }, signal).then(unwrap)
  }
  return { config, persistence, open, invoke, execute, unwrap }
}
