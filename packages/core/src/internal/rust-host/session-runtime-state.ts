import type { AgentSession } from "../../agent/define/session.ts"
import { agentPolicy } from "./agent-policy.ts"
import { states } from "./run-engine-session.ts"
import type { RuntimeSessionConfiguration, attachRuntimeSession } from "./agent-session-runtime-binding.ts"

type Attachment = Parameters<typeof attachRuntimeSession>
type Operations = Attachment[3] & { stream: Attachment[1]; pending: Attachment[2] }
const executions = new WeakMap<AgentSession, Operations>()
const configurations = new WeakMap<AgentSession, RuntimeSessionConfiguration>()

function configure(session: AgentSession, input: RuntimeSessionConfiguration) {
  const memoryBindingId = input.memory?.bindingId
  const settings = { ...input }
  if (memoryBindingId !== undefined) {
    const state = states.get(session)
    if (state) state.memoryBindingId = memoryBindingId
    settings.memoryBindingId = memoryBindingId
  }
  configurations.set(session, Object.freeze(settings))
}

function release(session: AgentSession) {
  const settings = configurations.get(session)
  if (!settings) return
  const { provider, model, memoryBindingId } = settings
  const metadata = { provider, model }
  if (memoryBindingId !== undefined) Object.assign(metadata, { memoryBindingId })
  configurations.set(session, Object.freeze(metadata))
}

function invoke(session: AgentSession, operation: string, args: unknown): unknown {
  const methods = executions.get(session)
  if (!methods) return agentPolicy("sessionRuntimeBinding", { available: false })
  if (operation === "configure") {
    configure(session, args as RuntimeSessionConfiguration)
    const { onConfigure } = methods
    return onConfigure()
  }
  const callback = methods[operation as "stream" | "pending" | "compact"]
  if (!callback) return agentPolicy("sessionRuntimeBinding", { available: false })
  return Reflect.apply(callback, undefined, args as unknown[])
}

export function runtimeBinding<T>(operation: string, session: AgentSession, args?: unknown): T {
  if (operation === "attach") {
    const [stream, pending, { compact, onConfigure }] = args as [Attachment[1], Attachment[2], Attachment[3]]
    executions.set(session, { stream, pending, onConfigure, ...compact !== undefined && { compact } })
    return undefined as T
  }
  if (operation === "configuration") return configurations.get(session) as T
  if (operation === "release") return release(session) as T
  return invoke(session, operation, args) as T
}
