import { expect, it } from 'vitest'
import type { ObservationDeliveryBatch } from '@alvin0/ai-agent-sdk-core/observability'
import { captureRuntimeJournalBatch } from '../../packages/observability-node/src/journal/runtime-batch.ts'
import { captureRuntimeJournalItem, parseRuntimeJournalLine } from '../../packages/observability-node/src/journal/runtime-frame.ts'
import { captureRuntimeJournalOptions } from '../../packages/observability-node/src/journal/runtime-options.ts'
import type { JsonlObservationJournalOptions } from '../../packages/observability-node/src/journal/types.ts'
import fixture from '../fixtures/parity/observability-companions/journal-runtime-frame.json'

it('replays TypeScript runtime journal frames and batch acknowledgments', () => {
  const batch = fixture.batch as unknown as ObservationDeliveryBatch
  const items = [...batch.events, ...batch.runRecords]
  for (const [index, { captured, read }] of fixture.frames.entries()) {
    expect(captureRuntimeJournalItem(items[index]!)).toEqual(captured)
    expect(parseRuntimeJournalLine(captured.line, read.segment, read.line)).toEqual(read)
  }
  const { items: captured, ...receipt } = captureRuntimeJournalBatch(batch)
  expect(captured).toEqual(fixture.frames.map(frame => frame.captured))
  expect(receipt).toEqual(fixture.receipt)
  expect(Object.isFrozen(receipt.acknowledgment)).toBe(true)
  expect(() => captureRuntimeJournalItem({ ...batch.runRecords[0]!, runId: ['invalid'] } as never))
    .toThrow(expect.objectContaining(fixture.captureFailure))
  expect(() => parseRuntimeJournalLine('{}', 'journal.jsonl', 1)).toThrow(expect.objectContaining(fixture.parseFailure))
})

it('replays TypeScript runtime journal option defaults and validation', () => {
  const options = captureRuntimeJournalOptions(fixture.options.input as JsonlObservationJournalOptions)
  expect(JSON.parse(JSON.stringify(options))).toEqual(fixture.options.expected)
  expect(Object.isFrozen(options.supportedBoundaries)).toBe(true)
  for (const [input, error] of fixture.options.failures) {
    expect(() => captureRuntimeJournalOptions(input as JsonlObservationJournalOptions))
      .toThrow(expect.objectContaining(error as object))
  }
})
