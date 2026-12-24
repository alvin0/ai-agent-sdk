import { settlesWithin } from "./run-host-executor.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import type { AgentResponse, AgentRunHandle } from "../../agent/define/session-contract.ts"

export async function consumeWithObserver(
  run: AgentRunHandle,
  observer: (event: AgentRunEvent) => void | Promise<void>,
  timeoutMs: number,
): Promise<AgentResponse> {
  let attached = true
  for await (const event of run) {
    if (!attached) continue
    try {
      const work = observer(event)
      if (work !== undefined) attached = await settlesWithin(Promise.resolve(work), timeoutMs)
    } catch {
      // A rejected observer call does not change the run outcome.
    }
  }
  return run.result
}
