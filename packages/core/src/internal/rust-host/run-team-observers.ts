import type { AgentRunEvent } from '../../agent/mode/run-agent.ts'
import type { ManagedAgentTeamOptions } from '../../agent/team/managed-types.ts'
import type { AgentInvocationOptions } from '../../agent/define/session.ts'
import type { teamDeliveryConfig } from './run-team-delivery-config.ts'
import type { ManagedBinding } from './run-team-admission.ts'
import { settleSessionObserver } from './agent-session-observer.ts'
export function teamObservers(delivery: NonNullable<ReturnType<typeof teamDeliveryConfig>>,
  options: ManagedAgentTeamOptions, plan: ManagedBinding["observers"]) {
  const team = delivery.agentObserver
  const worker = options.onWorkerEvent
  const { timeout, lead } = plan
  const publish = (name: string, event: AgentRunEvent) =>
    settleSessionObserver(value => team!(name, value), event, timeout)
  function leadInvocation(name: string, invocation?: AgentInvocationOptions): AgentInvocationOptions | undefined {
    const captured = invocation === undefined ? undefined : { ...invocation }
    if (lead === null) return captured
    const observer = captured?.onEvent
    return { ...captured, async onEvent(event: AgentRunEvent) {
      const targets = { team: () => publish(name, event), local: () => observer?.call(invocation, event) }
      for (const key of lead) await targets[key]()
    } }
  }
  const targets = { local: worker!, team: publish }
  const recipients = plan.worker?.map(key => targets[key])
  const reportWorker = recipients === undefined ? worker : async (name: string, event: AgentRunEvent) => {
    for (const receive of recipients) await receive(name, event)
  }
  return { reportWorker, leadInvocation }
}
