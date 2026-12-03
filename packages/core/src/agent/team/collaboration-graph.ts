import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { taskError } from './collaboration-task-state.ts'
import type { CollaborationTask } from './collaboration-types.ts'

const UNKNOWN_TASK = 0xffffffff

export function assertTaskGraph(tasks: ReadonlyMap<string, CollaborationTask>): void {
  const rust = getRustRuntime()
  if (rust === undefined) return assertCompatibilityGraph(tasks)
  const ids = [...tasks.keys()]
  const nodes = new Map(ids.map((id, index) => [id, index]))
  const blockers: string[] = []
  const offsets = new Uint32Array(ids.length + 1)
  let index = 0
  for (const task of tasks.values()) {
    task.blockedBy.forEach(blocker => blockers.push(blocker))
    offsets[++index] = blockers.length
  }
  const issue = rust.checkTaskGraph(offsets, Uint32Array.from(blockers, id => nodes.get(id) ?? UNKNOWN_TASK))
  if (issue > 0) taskError(`task dependency cycle at '${ids[issue - 1]}'`, 'TEAM_TASK_DEPENDENCY_CYCLE')
  if (issue < 0) taskError(`missing blocker '${blockers[-issue - 1]}'`, 'TEAM_TASK_NOT_FOUND')
}

function assertCompatibilityGraph(tasks: ReadonlyMap<string, CollaborationTask>): void {
  const visiting = new Set<string>(), visited = new Set<string>()
  const visit = (id: string): void => {
    if (visiting.has(id)) taskError(`task dependency cycle at '${id}'`, 'TEAM_TASK_DEPENDENCY_CYCLE')
    if (visited.has(id)) return
    const task = tasks.get(id)
    if (task === undefined) taskError(`missing blocker '${id}'`, 'TEAM_TASK_NOT_FOUND')
    visiting.add(id)
    task.blockedBy.forEach(visit)
    visiting.delete(id)
    visited.add(id)
  }
  tasks.forEach(task => visit(task.id))
}
