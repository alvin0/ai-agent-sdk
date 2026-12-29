import type { AgentSession } from "../../agent/define/session.ts"
import type { SessionLifecycle } from "../../agent/hooks/session.ts"
import { createHookSessionHost, type HookSessionHost } from "./agent-hook-lifecycle.ts"
import { agentPolicy } from "./agent-policy.ts"

export interface LifecycleHost extends HookSessionHost {
  invoke(name: string, args: unknown[]): unknown
}

// A session with no registry has no hook inbox or pending invocation. It only owns its open bit.
class Inactive implements LifecycleHost {
  readonly registry = undefined
  private closed = false

  invoke(name: string, args: unknown[]) {
    switch (name) {
      case "assertOpen":
        if (this.closed) agentPolicy("hookLifecycleOpen", true)
        return
      case "createScope": case "trackIn": return
      case "prompt": return Promise.resolve(args[0])
      case "end":
        if (args[0] === "close") this.closed = true
        return Promise.resolve()
      default: return Promise.resolve()
    }
  }
}

export function initializeSessionLifecycle(owner: SessionLifecycle, session: AgentSession) {
  Object.assign(owner, { registry: undefined, scope: undefined, host: undefined, source: "startup" })
  const config = session.options.lifecycleHooks
  const host = config === undefined ? new Inactive() : createHookSessionHost(owner, session, config)
  Object.assign(owner, { host, registry: host.registry })
}
