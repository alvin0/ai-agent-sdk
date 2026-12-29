import { sessionBinding } from "./session-bindings.ts"
import { controlScope } from "./run-team-scopes.ts"
import type { Wait } from "./run-team-grants.ts"
import type { controlWaits } from "./run-team-waits.ts"

type Plan = { kind: "closed" } | { kind: "store" }
  | { kind: "change"; lead: boolean; create: boolean }
  | { kind: "execute"; lead: boolean }

type Operation = Promise<unknown>
type Command = [member: number, tool: string, request: unknown, signal: AbortSignal]
type Host = {
  terminal?: unknown
  closedSignal: AbortSignal
  leadName: string
  capabilities: Map<number, { worker: { name: string } }>
  controls: Set<Operation>
  waits: ReturnType<typeof controlWaits>
  memory?: { control(...args: Command): Operation }
  board?: { change(name: string, create: boolean, request: unknown, signal: AbortSignal): Operation }
  team: { executeControl(...args: [...Command, Wait, boolean | undefined]): Operation }
}

export function runControl(state: Host, member: number, tool: string, request: unknown,
  parent: AbortSignal, wait: Wait, full?: boolean) {
  const control = { member, tool, closed: state.terminal !== undefined,
    store: state.memory !== undefined, board: state.board !== undefined }
  const plan = sessionBinding<Plan>({ operation: { control } })
  if (plan.kind === "closed") return Promise.reject(state.closedSignal.reason)
  const scope = controlScope(parent, state.closedSignal)
  const { signal } = scope
  function perform(action: Exclude<Plan, { kind: "closed" }>) {
    switch (action.kind) {
      case "store": return state.memory!.control(member, tool, request, signal)
      case "change": {
        const name = action.lead ? state.leadName : state.capabilities.get(member)!.worker.name
        return state.board!.change(name, action.create, request, signal)
      }
      case "execute": {
        const listen = action.lead ? state.waits.interruptibleWait(wait) : wait
        return state.team.executeControl(member, tool, request, signal, listen, full)
      }
    }
  }
  const operation = perform(plan)
  state.controls.add(operation)
  return operation.finally(() => {
    state.controls.delete(operation)
    scope.dispose()
  })
}
