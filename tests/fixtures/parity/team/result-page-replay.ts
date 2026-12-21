import { resultTool } from '../../../../packages/core/src/agent/team/team-result-tool.ts'
import type { TeamToolsHost } from '../../../../packages/core/src/agent/team/team-tool-host.ts'
import type { AgentTeamMember } from '../../../../packages/core/src/agent/team/types.ts'
import type { ToolRunContext } from '../../../../packages/core/src/agent/tool/definition.ts'

export function resultPageSchedule(seed: number) {
  const text = 'α🧪\n'.repeat(45 + seed)
  const member: AgentTeamMember = {
    name: 'worker', agentId: 'fixture', kind: 'local', role: 'peer', status: 'failed', deliveries: ['wakeup'],
    error: text, outcome: { kind: 'failed', status: 'timeout', text, message: text, structured: { findings: text } },
  }
  const pages = [
    { target: 'worker', maxBytes: 256 },
    { target: 'worker', field: 'structured', maxBytes: 256 },
    { target: 'worker', field: 'structured', offset: 30, maxBytes: 256 },
    { target: 'worker', field: 'error', offset: 3, maxBytes: 256 },
    { target: 'worker', offset: 2 },
    { target: 'worker', field: 'wrong' },
    { target: 'unknown' },
  ]
  return { member, pages }
}

export async function replayResultPages(member: AgentTeamMember, pages: readonly unknown[]): Promise<unknown[]> {
  const tool = resultTool({ members: () => [member], retainedResult: () => undefined } as unknown as TeamToolsHost)
  return Promise.all(pages.map(async input => {
    try {
      return { value: await tool.execute(tool.parse!(input), {} as ToolRunContext) }
    } catch (error) {
      const { name, message } = error as Error
      return { error: { name, message } }
    }
  }))
}
