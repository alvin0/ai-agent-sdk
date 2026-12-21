import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { ObservationEvent } from '@alvin0/ai-agent-sdk-core'
import { expect, it } from 'vitest'
import { JsonlObservationJournalExporter } from '../../packages/observability-node/src/journal.ts'
import { batch } from './observability-journal-fixtures.ts'
import fixture from '../fixtures/parity/observability-companions/journal-advanced.json'

it('replays the advanced journal stage, delivery and acknowledgment recording', async () => {
  const root = await mkdtemp(join(tmpdir(), 'journal-advanced-parity-'))
  const { batchId } = fixture
  const event = fixture.event as unknown as ObservationEvent
  const signal = new AbortController().signal
  const journal = new JsonlObservationJournalExporter({
    rootDir: root, mode: 'audit', now: () => new Date(event.occurredAt), segmentId: () => 'parity-recording',
  })
  try {
    const staged = journal.stage(event)
    expect(journal.stage(event) === staged).toBe(fixture.sharedStage)
    await staged
    const ack = await journal.export(batch(batchId, [event]), signal)
    const before = (await journal.stats()).unacknowledgedEvents
    const count = await journal.acknowledgeBatch(batchId)
    const after = (await journal.stats()).unacknowledgedEvents
    const recovery = await journal.recover()
    const outcome = { ack, before, count, after, payloads: recovery.records.map(record => record.payloadJson) }
    expect(outcome).toEqual(fixture.outcome)
  } finally {
    await journal.shutdown(signal)
    await rm(root, { recursive: true, force: true })
  }
})
