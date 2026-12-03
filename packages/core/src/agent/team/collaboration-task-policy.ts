import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { CollaborationTask, UpdateCollaborationTask } from './collaboration-types.ts'

const ACTION = { claim: 0, release: 1, complete: 2, reopen: 3, annotate: 4 } as const
const STATUS = { pending: 0, claimed: 1, completed: 2 } as const
const UNKNOWN_ACTION = 5

export const TASK_EDIT = {
  stale: 1,
  ownerRequired: 2,
  blocked: 3,
  leadRequired: 4,
  completedDependent: 5,
  alreadyClaimed: 6,
  invalidTransition: 7,
  claim: 8,
  release: 9,
  complete: 10,
  reopen: 11,
  annotate: 12,
  unknown: 13,
} as const

interface EditFacts {
  readonly currentRevision: boolean
  readonly actorIsLead: boolean
  readonly ownerAllowsEdit: boolean
  readonly ready: boolean
  readonly hasCompletedDependent: boolean
}

export function decideTaskEdit(
  action: UpdateCollaborationTask['action'], status: CollaborationTask['status'], facts: EditFacts,
): number {
  const rust = getRustRuntime()
  if (rust === undefined) return compatibilityEdit(action, status, facts)
  const actionCode = typeof action === 'string' && Object.hasOwn(ACTION, action) ? ACTION[action] : UNKNOWN_ACTION
  return rust.taskEdit(actionCode, STATUS[status], encodeFacts(facts))
}

function encodeFacts(facts: EditFacts): number {
  return Number(facts.currentRevision)
    | (Number(facts.actorIsLead) << 1)
    | (Number(facts.ownerAllowsEdit) << 2)
    | (Number(facts.ready) << 3)
    | (Number(facts.hasCompletedDependent) << 4)
}

function compatibilityEdit(
  action: UpdateCollaborationTask['action'], status: CollaborationTask['status'], facts: EditFacts,
): number {
  if (!facts.currentRevision) return TASK_EDIT.stale
  if (!ownerCanApply(action, facts)) return TASK_EDIT.ownerRequired
  if (action === 'complete' && !facts.ready) return TASK_EDIT.blocked
  if (action === 'reopen' && !facts.actorIsLead) return TASK_EDIT.leadRequired
  if (action === 'reopen' && facts.hasCompletedDependent) return TASK_EDIT.completedDependent
  return compatibilityTransition(action, status)
}

function ownerCanApply(action: UpdateCollaborationTask['action'], facts: EditFacts): boolean {
  return action === 'claim' || action === 'annotate' || facts.actorIsLead || facts.ownerAllowsEdit
}

function compatibilityTransition(
  action: UpdateCollaborationTask['action'], status: CollaborationTask['status'],
): number {
  switch (action) {
    case 'claim': return status === 'pending' ? TASK_EDIT.claim : TASK_EDIT.alreadyClaimed
    case 'release': return status === 'claimed' ? TASK_EDIT.release : TASK_EDIT.invalidTransition
    case 'complete': return status === 'claimed' ? TASK_EDIT.complete : TASK_EDIT.invalidTransition
    case 'reopen': return status === 'completed' ? TASK_EDIT.reopen : TASK_EDIT.invalidTransition
    case 'annotate': return TASK_EDIT.annotate
    default: return TASK_EDIT.unknown
  }
}
