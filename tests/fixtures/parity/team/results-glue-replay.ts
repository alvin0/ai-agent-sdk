import { TeamResults } from '../../../../packages/core/src/agent/team/team-results.ts'
import type { AgentTeamMember } from '../../../../packages/core/src/agent/team/types.ts'

interface ResultsRecording {
  compact: ReturnType<TeamResults['take']>
  duplicate: ReturnType<TeamResults['take']>
  released: boolean
  reopened: ReturnType<TeamResults['take']>
}

export function replayTeamResults(): ResultsRecording {
  const results = new TeamResults()
  const member: AgentTeamMember = {
    name: 'worker', agentId: 'worker', kind: 'local', role: 'peer', status: 'idle', deliveries: ['quiet'],
    outcome: { kind: 'failed', message: 'try again', text: 'first\n' + '"'.repeat(80) + '\nlast',
      structured: { item: '☕'.repeat(30) } },
  }
  const compact = results.take('lead', [member], 112)
  const duplicate = results.take('lead', [member])
  const capture = results.capture('peer', [], ['worker'])
  results.publish([member])
  capture.close()
  capture.release()
  const released = results.takeReleased('peer', ['worker']).get('worker') === member.outcome
  results.archive(member)
  const reopened = results.take('peer', results.select([], ['worker']), 112)
  return { compact, duplicate, released, reopened }
}
