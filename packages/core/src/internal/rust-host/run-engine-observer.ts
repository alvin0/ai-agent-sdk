import type { HandoffReceipt } from "./run-engine-stream.ts"
import { settlesWithin } from "./run-host-executor.ts"
import type { AgentInvocationOptions, AgentResponse, AgentRunHandle } from "../../agent/define/session-contract.ts"

export async function consumeWithObserver(
  run: AgentRunHandle, observer: NonNullable<AgentInvocationOptions["onEvent"]>,
  timeoutMs: number, drive?: { stream?: { settled: { handoff: HandoffReceipt } } },
): Promise<AgentResponse> {
  for await (const event of run) {
    try {
      drive?.stream?.settled.handoff.sent(event.type)
      const work = observer(event)
      drive?.stream?.settled.handoff.returned()
      if (work !== undefined) await settlesWithin(Promise.resolve(work), timeoutMs)
    } catch {
      // A rejected observer call does not change the run outcome.
    }
  }
  return run.result
}
