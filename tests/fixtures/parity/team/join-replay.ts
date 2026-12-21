import { joinManagedTeam } from '../../../../packages/core/src/agent/team/managed-join.ts'

export const cases = ['already settled', 'synthesize once', 'exhaust synthesis', 'member rejects'] as const

export async function replayJoin(scenario: typeof cases[number]) {
  const trace: string[] = []
  let synthesis = scenario === 'synthesize once' || scenario === 'exhaust synthesis'
  const failure = Symbol('member rejected')
  const host = {
    leadName: 'lead',
    team: {
      async whenIdle() { trace.push('idle') },
      wake() { trace.push('wake'); synthesis = scenario === 'exhaust synthesis' },
    },
    settlements: {
      deliveredRevision: 0, hasPending: false,
      throwLeadFailure() { trace.push('check lead') },
      async whenFlushed() { trace.push('flushed') },
    },
    lead: () => ({ inject() { trace.push('inject') } }),
    workers: () => [],
    preparing: () => [],
    hasInputs: () => false,
    needsSynthesis: () => synthesis,
    closing() { trace.push('closing'); return [] },
    async joinMembers() { trace.push('members'); if (scenario === 'member rejects') throw failure },
    async joinCollaboration() { trace.push('collaboration') },
  } as unknown as Parameters<typeof joinManagedTeam>[0]
  let rejected = false
  try { await joinManagedTeam(host) }
  catch (error) {
    if (error !== failure) throw error
    rejected = true
  }
  return { scenario, trace, rejected }
}
