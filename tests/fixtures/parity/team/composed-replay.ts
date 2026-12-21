import {
  DefinedAgentTeam, type DefinedAgentTeamOptions,
} from '../../../../packages/core/src/agent/team/composed.ts'
import { AgentTeam } from '../../../../packages/core/src/agent/team/team.ts'

export interface ComposeMember {
  id: string
  name?: string
  role?: 'lead' | 'peer'
  fail?: boolean
}

export function composeSchedule(seed: number): ComposeMember[] {
  return [{ id: 'alpha' }, { id: 'beta', name: 'lead', role: 'lead' }, { id: 'omega', fail: seed % 2 !== 0 }]
}

export async function replayComposed(members: readonly ComposeMember[]) {
  const team = new AgentTeam({ id: 'composed-fixture' })
  const denied = new Error('compose failed')
  const attached: unknown[] = []
  let error: unknown = null
  let names: readonly string[] = []
  try {
    const definitions = members.map(({ id, name, role, fail }) => ({ name, role, agent: {
      id,
      createSession({ team: attachment }: { team: { team: AgentTeam; name: string; role?: 'lead' | 'peer' } }) {
        attached.push([attachment.name, attachment.role ?? null])
        if (fail) throw denied
        const session = {
          definition: { id }, conversationId: id, isRunning: false,
          inject: () => 0, whenIdle: async () => {}, runPending: async () => {},
        }
        attachment.team.attach(session, attachment)
        return session
      },
    } }))
    names = new DefinedAgentTeam({ team, members: definitions } as unknown as DefinedAgentTeamOptions).sessionNames()
  } catch (failure) {
    const { name, message } = failure as Error
    error = { name, message, same: failure === denied }
  }
  const live = team.members().map(({ name, role }) => [name, role])
  await team.dispose()
  return { attached, names, live, error }
}
