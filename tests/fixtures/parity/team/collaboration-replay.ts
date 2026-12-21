import { CollaborationTaskBoard } from '../../../../packages/core/src/agent/team/collaboration-board.ts'
import { CollaborationNotifications } from '../../../../packages/core/src/agent/team/collaboration-notifications.ts'
import type { AgentTeam } from '../../../../packages/core/src/agent/team/team.ts'
import type { TeamSessionPort } from '../../../../packages/core/src/agent/team/contracts.ts'
import type {
  CreateCollaborationTask, UpdateCollaborationTask,
} from '../../../../packages/core/src/agent/team/collaboration-types.ts'

export interface BoardStep {
  actor: string
  input: CreateCollaborationTask | UpdateCollaborationTask
  reject?: boolean
}

export function boardSchedule(seed: number): BoardStep[] {
  const actor = seed % 2 === 0 ? 'alice' : 'bob'
  const other = actor === 'alice' ? 'bob' : 'alice'
  const root = `root-${seed}`
  const child = `child-${seed}`
  const edit = (id: string, expectedRevision: number, action: UpdateCollaborationTask['action'],
    owner = actor): BoardStep => ({ actor: owner, input: { id, action, expectedRevision } })
  return [
    { actor, input: { id: root, title: 'Collect findings' } },
    { actor, input: { id: child, title: 'Write summary', blockedBy: [root] } },
    { actor, input: { id: 'missing', title: 'Wait', blockedBy: ['unknown'] } },
    { actor, input: { id: 'cycle', title: 'Wait', blockedBy: ['cycle'] } },
    edit(child, 1, 'claim'),
    edit(child, 2, 'complete'),
    edit(root, 1, 'claim'),
    edit(root, 2, 'release', other),
    { ...edit(root, 2, 'complete'), reject: true },
    { actor, input: { id: root, action: 'complete', expectedRevision: 2, result: '🔬 Evidence' } },
    edit(child, 2, 'complete'),
    edit(root, 3, 'reopen', 'lead'),
    edit(child, 3, 'reopen', 'lead'),
    edit(root, 3, 'reopen', 'lead'),
    edit(root, 3, 'claim', other),
    edit(root, 4, 'claim', other),
  ]
}

export async function replayBoard(steps: readonly BoardStep[]): Promise<{ states: unknown[]; events: unknown[] }> {
  const events: unknown[] = []
  const denied = new Error('gate denied')
  let reject = false
  const sessions = new Map<string, TeamSessionPort>()
  for (const name of ['alice', 'bob', 'lead']) {
    sessions.set(name, { inject(message) {
      events.push(['notice', name, message.content[0]?.type === 'text' && message.content[0].text])
      return 1
    } } as TeamSessionPort)
  }
  const team = {
    members: () => [...sessions.keys()].map(name => ({ name, status: 'idle' })),
    wake(name: string) { events.push(['wake', name]) },
  } as unknown as AgentTeam
  const notices = new CollaborationNotifications(team, 'lead', sessions, () => {})
  const board = new CollaborationTaskBoard({ maxTasks: 3 }, {
    lead: 'lead',
    signal: new AbortController().signal,
    assertMember() {},
    async beforeChange(actor, action, task) {
      events.push(['before', actor, action, task.id, task.revision])
      if (reject) throw denied
    },
    changed(before, after, actor, { operation, task }) {
      events.push(['commit', actor, operation, task.id, task.revision])
      notices.changed(before, after)
    },
  })
  const states = []
  for (const { actor, input, reject: fail } of steps) {
    reject = fail === true
    let result: unknown
    try {
      result = 'action' in input ? await board.update(actor, input) : await board.create(actor, input)
    } catch (error) {
      const fault = error as Error & { code?: string }
      result = { name: fault.name, message: fault.message, code: fault.code ?? null, same: error === denied }
    }
    states.push({ result, tasks: board.list() })
  }
  return { states, events }
}
