import { getPersistentRustRuntime } from '../../internal/rust-runtime/index.ts'
import { utf16Units } from '../../primitives/utf16.ts'
import type { HistoryEntry } from './types.ts'

interface AssistantIds {
  record(id: string, position: number): void
  hasAt(id: string, position: number): boolean
}

interface Journal {
  index?: AssistantIds
  position: number
}

const journals = new WeakMap<object, Journal>()

export function trackAssistantIds(history: object): void {
  journals.set(history, { position: 0 })
}

export function recordAssistantIds(history: object, entry: HistoryEntry, position: number): void {
  if (entry.event.kind !== 'assistant') return
  const journal = journals.get(history)
  if (journal === undefined) return
  try {
    for (const block of entry.event.message.content) {
      if (block.type !== 'tool-call') continue
      journal.index ??= createAssistantIds()
      journal.index.record(block.id, position)
    }
    journal.position = position
  } catch {
    // A failed optional index update must not roll back the committed journal.
    // In-flight prefix lookups still hold their original index and cutoff.
    journals.delete(history)
  }
}

/** Pin a committed prefix before evaluating the new round's tool-call getters. */
export function assistantIdSnapshot(history: object): ((id: string) => boolean) | undefined {
  const journal = journals.get(history)
  if (journal === undefined) return undefined
  const { position, index } = journal
  return id => typeof id === 'string' && index?.hasAt(id, position) === true
}

function createAssistantIds(): AssistantIds {
  const Index = getPersistentRustRuntime()?.AssistantToolIdIndex
  if (Index === undefined) return new CompatibilityAssistantIds()
  const binding = new Index()
  return {
    record(id, position) {
      if (binding.recordText === undefined) binding.record(utf16Units(id), position)
      else binding.recordText(id, position)
    },
    hasAt: (id, position) => binding.hasTextAt?.(id, position) ?? binding.hasAt(utf16Units(id), position),
  }
}

class CompatibilityAssistantIds implements AssistantIds {
  private readonly positions = new Map<string, number>()

  record(id: string, position: number): void {
    if (!this.positions.has(id)) this.positions.set(id, position)
  }

  hasAt(id: string, position: number): boolean {
    const first = this.positions.get(id)
    return first !== undefined && first <= position
  }
}
