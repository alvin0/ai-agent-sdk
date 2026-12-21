import { waitForSettlement } from '../../async/index.ts'
import type { AgentRunEvent } from '../../agent/mode/run-agent.ts'

export function settleSessionObserver(
  observer: (event: AgentRunEvent) => void | Promise<void>,
  event: AgentRunEvent,
  timeoutMs: number,
): Promise<boolean> {
  return waitForSettlement(Promise.resolve().then(() => observer(event)), timeoutMs)
}
