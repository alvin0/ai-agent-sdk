import { runWakeLoop } from '../../../../packages/core/src/agent/team/team-wake.ts'
import { createTeamWakeState } from '../../../../packages/core/src/agent/team/team-policy.ts'
import type { AgentMemberOutcome } from '../../../../packages/core/src/agent/team/types.ts'
import type { LocalMemberRuntime } from '../../../../packages/core/src/agent/team/team-runtime-types.ts'

export const cases = ['complete', 'already answered', 'request during run', 'failure', 'cancel'] as const

export async function replayWake(scenario: typeof cases[number]): Promise<{
  scenario: typeof cases[number]; events: string[]; pending: boolean; outcome: AgentMemberOutcome | null
}> {
  const controller = new AbortController()
  const events: string[] = []
  const wakeState = createTeamWakeState()
  let times = 0
  wakeState.request(1, false)
  const member = {
    name: 'fixture',
    wakeState,
    session: {
      whenIdle() { events.push('idle'); return Promise.resolve() },
      hasUnansweredInput() { return scenario !== 'already answered' },
      lastOutcome() { return { text: 'Earlier response' } },
      async runPending() {
        events.push('run')
        if (++times === 1 && scenario === 'request during run') wakeState.request(2, true)
        if (scenario === 'failure') throw new Error('provider failed')
        if (scenario === 'cancel') controller.abort(new Error('cancelled'))
        return { text: 'New response' }
      },
    },
  } as unknown as LocalMemberRuntime
  await runWakeLoop(member, controller.signal, {
    emit: event => events.push(event.type),
    observeAgentEvent: () => Promise.resolve(),
  })
  return { scenario, events, pending: wakeState.pending(), outcome: member.outcome ?? null }
}
