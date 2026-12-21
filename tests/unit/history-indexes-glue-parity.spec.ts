import { expect, it } from 'vitest'
import { assistantIdSnapshot, recordAssistantIds, trackAssistantIds } from '../../packages/core/src/agent/history/assistant-tool-ids.ts'
import { indexedTaskChange, indexedUnansweredInput, invalidateJournalRange, trackHistoryJournal } from '../../packages/core/src/agent/history/journal-indexes.ts'
import type { HistoryEntry } from '../../packages/core/src/agent/history/types.ts'
import assistant from '../fixtures/parity/history/assistant-tool-ids-glue.json'
import journal from '../fixtures/parity/history/journal-indexes-glue.json'

it('replays indexed terminal queries across journal growth and invalidation', () => {
  const history = {}
  const log: HistoryEntry[] = []
  trackHistoryJournal(history, log)
  for (const [index, expected] of journal.rows.entries()) {
    while (log.length < expected.length) {
      const kind = journal.sources[log.length]
      const event = kind === 'assistant' ? { kind } : { kind: 'user', message: { source: { kind } } }
      log.push({ seq: log.length + 1, event } as HistoryEntry)
    }
    if (index === journal.rows.length - 1) invalidateJournalRange(history)
    expect(indexedTaskChange(history, expected.from) ?? null).toBe(expected.changed)
    expect(indexedUnansweredInput(history) ?? null).toBe(expected.unanswered)
  }
})

it('pins the assistant tool ID snapshot across later journal appends', () => {
  const history = {}
  trackAssistantIds(history)
  const snapshots = [assistantIdSnapshot(history)]
  for (const [index, id] of assistant.ids.entries()) {
    const event = { kind: 'assistant', message: { content: [{ type: 'tool-call', id }] } }
    recordAssistantIds(history, { event } as unknown as HistoryEntry, index + 1)
    snapshots.push(assistantIdSnapshot(history))
  }
  expect(snapshots.map(snapshot => assistant.ids.map(id => snapshot?.(id)))).toEqual(assistant.rows)
})
