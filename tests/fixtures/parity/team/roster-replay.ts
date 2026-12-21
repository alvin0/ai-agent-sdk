import { TeamRoster } from '../../../../packages/core/src/agent/team/team-roster.ts'
import type { TeamSessionPort } from '../../../../packages/core/src/agent/team/contracts.ts'

export interface Step {
  op: 'attach' | 'lead' | 'link' | 'detach' | 'unlink' | 'release' | 'reserve' | 'clear'
  name: string
}

export function replayRoster(steps: readonly Step[]) {
  const roster = new TeamRoster({ id: 'recorded', maxMembers: 3, maxMetadataBytes: 1024, emit() {} })
  const unlink = new Map<string, () => void>()
  return steps.map(({ op, name }) => {
    let result: unknown = null
    try {
      switch (op) {
        case 'attach':
        case 'lead':
          roster.attach({ isRunning: false, definition: { id: name } } as TeamSessionPort, op === 'lead' ? { name, role: 'lead' } : { name })
          break
        case 'link':
          unlink.set(name, roster.linkAgent({ name, transport: {
            protocol: 'fixture', agentId: name,
            async send() { return { kind: 'message', succeeded: true, text: 'done', contextId: 'fixture' } },
          } }))
          break
        case 'detach': roster.detach(name); break
        case 'unlink': unlink.get(name)?.(); break
        case 'release': result = roster.releaseSlot(name); break
        case 'reserve': roster.reserveSlot(name); break
        case 'clear': roster.clear(); break
      }
    } catch (error) {
      result = (error as Error).message
    }
    return { result, members: roster.members().map(({ name, kind, role }) => ({ name, kind, role })) }
  })
}
