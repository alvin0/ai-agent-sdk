import { mkdtemp, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import type { ObservationDeliveryBatch } from '@alvin0/ai-agent-sdk-core/observability'
import { JOURNAL_FILES } from '../../packages/observability-node/src/journal/config.ts'
import { captureRuntimeJournalOptions } from '../../packages/observability-node/src/journal/runtime-options.ts'
import { RuntimeJsonlJournal } from '../../packages/observability-node/src/journal/runtime-store.ts'
import fixture from '../fixtures/parity/observability-companions/journal-delivery.json'

it('replays the TypeScript runtime journal delivery and repeated acknowledgment', async () => {
  const root = await mkdtemp(join(tmpdir(), 'journal-delivery-parity-'))
  const signal = new AbortController().signal
  const journal = new RuntimeJsonlJournal(captureRuntimeJournalOptions({ rootDir: root, mode: 'audit' }))
  try {
    await journal.ready(signal)
    const batch = fixture.batch as unknown as ObservationDeliveryBatch
    const ack = await journal.export(batch, signal)
    const repeated = await journal.export(batch, signal)
    expect(ack).toEqual(fixture.ack)
    expect(ack === repeated).toBe(fixture.sameAck)
    const cursor = await readFile(join(root, JOURNAL_FILES.runtimeDirectory, JOURNAL_FILES.runtimeCursor), 'utf8')
    expect(JSON.parse(cursor)).toEqual(fixture.cursor)
  } finally {
    await journal.shutdown(signal)
    await rm(root, { recursive: true, force: true })
  }
})
