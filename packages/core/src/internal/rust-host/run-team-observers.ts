import type { AgentRunEvent } from '../../agent/mode/run-agent.ts'
import type { ManagedAgentTeamOptions } from '../../agent/team/managed-types.ts'
import type { AgentInvocationOptions } from '../../agent/define/session.ts'
import type { teamDeliveryConfig } from './run-team-delivery-config.ts'
import { settleSessionObserver } from './agent-session-observer.ts'

/** The observers of a team: one for the runs that an input starts, one for the runs that the team starts. */
export function teamObservers(delivery: NonNullable<ReturnType<typeof teamDeliveryConfig>>,
  options: ManagedAgentTeamOptions, timeout: number) {
  const host = { onAgentEvent: delivery.agentObserver }
  const last = new Map<string, AgentRunEvent>()
  const send = async (name: string, event: AgentRunEvent) => {
    await settleSessionObserver(value => host.onAgentEvent?.(name, value), event, timeout)
  }
  const reportWake = host.onAgentEvent && ((name: string, event: AgentRunEvent) => {
    if (event.type !== 'agent-end') return send(name, event)
    // The observer gets this event after the team knows the result.
    last.set(name, event)
    return Promise.resolve()
  })
  function endWake(name: string): (() => Promise<void>) | undefined {
    const event = last.get(name)
    last.delete(name)
    return event && (() => send(name, event))
  }
  function wakeInvocation(name: string, signal?: AbortSignal): AgentInvocationOptions {
    return {
      ...(signal && { signal }),
      ...(reportWake && { onEvent: (event: AgentRunEvent) => reportWake(name, event) }),
    }
  }
  return { reportWorker: options.onWorkerEvent, reportWake, wakeInvocation, endWake }
}
