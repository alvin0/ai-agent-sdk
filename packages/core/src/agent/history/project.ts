import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { Message } from '../../message/index.ts'
import type { HistoryEntry } from './history.ts'

export interface HistorySurfaceNode {
  readonly seq: number
  readonly message: Message
}

const capturedMessages = new WeakSet<readonly Message[]>()
const capturedSurfaces = new WeakSet<readonly HistorySurfaceNode[]>()

export function isStoredHistoryMessages(messages: readonly Message[]): boolean {
  return capturedMessages.has(messages)
}

export function isStoredHistorySurface(surface: readonly HistorySurfaceNode[]): boolean {
  return capturedSurfaces.has(surface)
}

export function projectStoredMessages(
  entries: readonly HistoryEntry[], hasReplacement: boolean,
): readonly Message[] {
  const surface = projectStored(entries, hasReplacement)
  const messages = Object.freeze(surface.map(item => item.message))
  capturedMessages.add(messages)
  return messages
}

/** Rebuild the model-visible surface from an append-only history prefix. */
export function projectMessages(entries: readonly HistoryEntry[]): readonly Message[] {
  return Object.freeze(projectHistorySurface(entries).map(item => item.message))
}

/** Rebuild the model-visible surface while retaining durable log identities. */
export function projectHistorySurface(entries: readonly HistoryEntry[]): readonly HistorySurfaceNode[] {
  const visible: HistorySurfaceNode[] = []
  for (const entry of entries) {
    applyHistoryEntry(visible, entry)
  }
  return Object.freeze(visible.map(item => Object.freeze({ ...item })))
}

export function projectStoredHistory(
  entries: readonly HistoryEntry[], hasReplacement: boolean,
): readonly HistorySurfaceNode[] {
  const result = projectStored(entries, hasReplacement)
  capturedSurfaces.add(result)
  return result
}

function projectStored(
  entries: readonly HistoryEntry[], hasReplacement: boolean,
): readonly HistorySurfaceNode[] {
  const runtime = getRustRuntime()
  if (!hasReplacement || runtime === undefined) return projectHistorySurface(entries)
  const visible = runtime.projectHistoryIndexes(entries.length, projectionCommands(entries))
  return Object.freeze(Array.from(visible, index => {
    const entry = entries[index]!
    return Object.freeze({ seq: entry.seq, message: messageOf(entry)! })
  }))
}

function projectionCommands(entries: readonly HistoryEntry[]): Uint32Array {
  const commands: number[] = []
  for (const entry of entries) {
    const operation = entry.surfaceOp
    if (operation === 'append') {
      commands.push(messageOf(entry) === undefined ? 0 : 1)
    } else if (operation.targets === undefined) {
      commands.push(2, operation.from, operation.to)
    } else {
      commands.push(3, operation.targets.length)
      for (const seq of operation.targets) commands.push(seq)
    }
  }
  return Uint32Array.from(commands)
}

function applyHistoryEntry(visible: HistorySurfaceNode[], entry: HistoryEntry): void {
  const operation = entry.surfaceOp === 'append' ? undefined : entry.surfaceOp
  const targets = operation?.targets === undefined ? undefined : new Set(operation.targets)
  const insertionIndex = removeSelected(visible, operation, targets)
  const message = messageOf(entry)
  if (message !== undefined) visible.splice(insertionIndex, 0, { seq: entry.seq, message })
}

function removeSelected(
  visible: HistorySurfaceNode[],
  operation: Exclude<HistoryEntry['surfaceOp'], 'append'> | undefined,
  targets: Set<number> | undefined,
): number {
  if (operation === undefined) return visible.length
  let insertionIndex: number | undefined
  let retained = 0
  for (const current of visible) {
    if (isSelected(current, operation, targets)) insertionIndex ??= retained
    else visible[retained++] = current
  }
  visible.length = retained
  return insertionIndex ?? retained
}

function isSelected(
  current: HistorySurfaceNode,
  operation: Exclude<HistoryEntry['surfaceOp'], 'append'>,
  targets: Set<number> | undefined,
): boolean {
  if (targets !== undefined) return targets.has(current.seq)
  return current.seq >= operation.from && current.seq <= operation.to
}

function messageOf(entry: HistoryEntry): Message | undefined {
  switch (entry.event.kind) {
    case 'user':
    case 'assistant':
      return entry.event.message
    case 'tool-result':
      return entry.event.message
    case 'tool-call':
    case 'compaction-start':
    case 'compaction-prune':
    case 'compaction-summary':
    case 'compaction-end':
      return undefined
  }
}
