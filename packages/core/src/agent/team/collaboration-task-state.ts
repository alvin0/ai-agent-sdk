import { AgentSdkError } from '../../errors/index.ts'
import { boundedString, positiveInteger } from './common.ts'
import type { CollaborationTask, CreateCollaborationTask, UpdateCollaborationTask } from './collaboration-types.ts'
import { decideTaskEdit, TASK_EDIT } from './collaboration-task-policy.ts'

export function taskError(message: string, code: string): never {
  throw new AgentSdkError(message, code)
}

export function taskId(value: unknown): string { return boundedString(value, 'task id', 128) }

function text(value: unknown, label: string): string {
  if (typeof value !== 'string') throw new TypeError(`${label} must be text`)
  return value
}

function strings(value: readonly string[], parse: (value: unknown) => string): readonly string[] {
  if (!Array.isArray(value)) throw new TypeError('task dependencies must be arrays')
  if (value.length > 128) throw new TypeError('task dependencies are limited to 128 entries')
  const result = value.map(parse)
  if (new Set(result).size !== result.length) throw new TypeError('task dependencies must be unique')
  return result
}

export function newTask(input: CreateCollaborationTask): CollaborationTask {
  return { id: taskId(input.id), revision: 1, title: boundedString(input.title, 'task title', 1024),
    status: 'pending', blockedBy: strings(input.blockedBy ?? [], taskId),
    notes: text(input.notes ?? '', 'notes'), result: '' }
}

export function taskReady(task: CollaborationTask, tasks: ReadonlyMap<string, CollaborationTask>): boolean {
  return task.blockedBy.every(id => tasks.get(id)?.status === 'completed')
}

function applyEdit(
  task: CollaborationTask, input: UpdateCollaborationTask, actor: string, edit: number,
): CollaborationTask {
  switch (edit) {
    case TASK_EDIT.claim:
      return { ...task, status: 'claimed', owner: actor }
    case TASK_EDIT.release: {
      const { owner: _owner, ...rest } = task
      return { ...rest, status: 'pending' }
    }
    case TASK_EDIT.complete:
      return { ...task, status: 'completed', result: text(input.result ?? '', 'result') }
    case TASK_EDIT.reopen: {
      const { owner: _owner, ...rest } = task
      return { ...rest, status: 'pending', result: '' }
    }
    case TASK_EDIT.annotate:
      return { ...task, notes: text(input.notes, 'notes') }
    default: return rejectEdit(task, input.action, edit)
  }
}

function rejectEdit(task: CollaborationTask, action: UpdateCollaborationTask['action'], edit: number): never {
  switch (edit) {
    case TASK_EDIT.stale:
      return taskError(`stale task '${task.id}'; current revision is ${task.revision}`, 'TEAM_TASK_STALE_REVISION')
    case TASK_EDIT.ownerRequired:
      return taskError(`task '${task.id}' requires its owner or lead`, 'TEAM_TASK_UNAUTHORIZED')
    case TASK_EDIT.blocked:
      return taskError('blocked tasks cannot complete', 'TEAM_TASK_BLOCKED')
    case TASK_EDIT.leadRequired:
      return taskError('only the lead can reopen completed tasks', 'TEAM_TASK_UNAUTHORIZED')
    case TASK_EDIT.completedDependent:
      return taskError('reopen completed dependents first', 'TEAM_TASK_HAS_DEPENDENTS')
    case TASK_EDIT.alreadyClaimed:
      return taskError('task must be pending', 'TEAM_TASK_ALREADY_CLAIMED')
    case TASK_EDIT.invalidTransition:
      return taskError(invalidTransitionMessage(action), 'TEAM_TASK_INVALID_TRANSITION')
    default:
      throw new TypeError('unknown task action')
  }
}

function invalidTransitionMessage(action: UpdateCollaborationTask['action']): string {
  if (action === 'release') return 'only claimed tasks can be released'
  if (action === 'complete') return 'only claimed tasks can complete'
  return 'only completed tasks can reopen'
}

function hasCompletedDependent(task: CollaborationTask, tasks: ReadonlyMap<string, CollaborationTask>): boolean {
  return [...tasks.values()].some(other => other.status === 'completed' && other.blockedBy.includes(task.id))
}

export function updateTask(task: CollaborationTask, input: UpdateCollaborationTask,
  identity: { actor: string; lead: string }, tasks: ReadonlyMap<string, CollaborationTask>): CollaborationTask {
  positiveInteger(input.expectedRevision, 'expectedRevision')
  const currentRevision = input.expectedRevision === task.revision
  const actorIsLead = identity.actor === identity.lead
  const edit = decideTaskEdit(input.action, task.status, {
    currentRevision, actorIsLead,
    ownerAllowsEdit: task.owner === undefined || task.owner === identity.actor,
    ready: currentRevision && input.action === 'complete' && taskReady(task, tasks),
    hasCompletedDependent: currentRevision && actorIsLead && input.action === 'reopen'
      && hasCompletedDependent(task, tasks),
  })
  const next = applyEdit(task, input, identity.actor, edit)
  return { ...next, revision: task.revision + 1,
    ...(input.notes === undefined ? {} : { notes: text(input.notes, 'notes') }) }
}
