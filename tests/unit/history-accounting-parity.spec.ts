import { describe, expect, it } from 'vitest'
import { RunLedger } from '../../packages/core/src/agent/accounting/ledger.ts'
import type { TrackedOperationKind } from '../../packages/core/src/agent/accounting/report.ts'
import type { ImageRetentionInfo, ImageRetentionOptions } from '../../packages/core/src/agent/history/image-retention.ts'
import { NOOP_OBSERVATION_PORT } from '../../packages/core/src/observation/index.ts'
import lifecycle from '../fixtures/parity/accounting/lifecycle.json'
import retention from '../fixtures/parity/history/retention.json'
import journal from '../fixtures/parity/history/journal.json'
import accounting from '../fixtures/parity/accounting/usage.json'
import { History } from '../../packages/core/src/agent/history/index.ts'
import { createTextMessage } from '../../packages/core/src/message/index.ts'
import { aggregateUsage } from '../../packages/core/src/agent/accounting/usage.ts'
import type { ModelCallReport, SafeErrorRecord } from '../../packages/core/src/observation/index.ts'

describe('TypeScript history and accounting recordings', () => {
  it('replays a journal, restores the replacement surface, and rejects the entire invalid batch', () => {
    const history = new History({ maxEntries: 5 })
    history.appendBatch(journal.writes as unknown as Parameters<History['appendBatch']>[0])
    expect(history.snapshot()).toEqual(journal.snapshot)
    const restored = History.fromSnapshot(history.snapshot(), { maxEntries: 5 })
    expect(restored.generation()).toBe(journal.generation)
    expect(restored.surface().map(node => node.seq)).toEqual(journal.surface)
    expect(() => restored.appendBatch(journal.rejected as unknown as Parameters<History['appendBatch']>[0]))
      .toThrow(expect.objectContaining(journal.rejection))
    expect(restored.snapshot()).toEqual(journal.snapshot)
  })

  it.each(accounting.map((record, index) => [index, record] as const))('replays usage record %s', (_, record) => {
    const errors: SafeErrorRecord[] = []
    const report = aggregateUsage(record.reports as unknown as readonly ModelCallReport[], errors)
    expect(report).toEqual(record.result)
    expect(errors).toEqual(record.errors)
  })

  it('preserves thrown values from snapshot property effects', () => {
    const marker = Object.freeze({ failure: 'snapshot version' })
    let thrown: unknown
    try {
      History.fromSnapshot({ get version(): never { throw marker }, entries: [] })
    } catch (error) {
      thrown = error
    }
    expect(thrown).toBe(marker)
  })
})

describe('TypeScript journal retention and ledger lifecycle recordings', () => {
  it('substitutes old images in order, preserves bytes and metrics, and restores the retained journal', () => {
    const history = new History()
    const receipts: ImageRetentionInfo[] = []
    const options = retention.options as ImageRetentionOptions
    history.configureImageRetention({ ...options, placeholder(info) {
      receipts.push(info)
      return '[redacted]'
    } })
    for (const writes of retention.writes) {
      history.appendBatch(writes as unknown as Parameters<History['appendBatch']>[0])
    }
    expect(() => history.appendBatch(retention.rejected as unknown as Parameters<History['appendBatch']>[0]))
      .toThrow(expect.objectContaining(retention.rejection))
    expect(receipts).toEqual(retention.receipts)
    expect(history.snapshot()).toEqual(retention.snapshot)
    expect(history.imageRetentionSnapshot()).toEqual(retention.metrics)
    const restored = History.fromSnapshot(history.snapshot(), {}, options)
    expect(restored.snapshot()).toEqual(retention.snapshot)
    expect(restored.imageRetentionSnapshot()).toEqual(retention.restoredMetrics)
  })

  it('rejects duplicate IDs across validation batches without committing any writes', () => {
    const history = new History()
    const writes = Array.from({ length: 512 }, () => ({
      event: { kind: 'user' as const, message: createTextMessage('input') },
    }))
    const duplicate = writes[0]!
    expect(() => history.appendBatch([...writes, duplicate]))
      .toThrow(`duplicate message id '${duplicate.event.message.id}'`)
    expect(history.entries()).toEqual([])
    expect(history.append(duplicate.event).seq).toBe(1)
  })

  it('preserves exceptions from placeholder result getters and leaves a failed batch uncommitted', () => {
    const failure = { kind: 'placeholder-failure' }
    const history = new History()
    history.configureImageRetention({ ...(retention.options as ImageRetentionOptions), placeholder() {
      return { type: 'text', get text(): string { throw failure } }
    } })
    const [first, second] = retention.writes as unknown as Parameters<History['appendBatch']>[0][]
    history.appendBatch(first!)
    const before = history.snapshot()
    let caught: unknown
    try {
      history.appendBatch(second!)
    } catch (error) {
      caught = error
    }
    expect(caught).toBe(failure)
    expect(history.snapshot()).toEqual(before)
    expect(history.imageRetentionSnapshot()?.persistedImagesPruned).toBe(0)
  })

  it('closes unfinished operations before reporting run integrity and accounting', async () => {
    const events: unknown[] = []
    const ledger = new RunLedger({ runId: 'run', agentId: 'agent', mode: 'basic', maxTurns: 4, observation: {
      ...NOOP_OBSERVATION_PORT,
      capture(event) {
        events.push([event.name, event.phase, event.data?.status ?? null])
        return { eventId: event.eventId, status: 'accepted', durable: false, boundary: 'none' }
      },
    } })
    for (const [kind, operationId] of lifecycle.operations) {
      ledger.startOperation(kind as TrackedOperationKind, { operationId: operationId! })
    }
    ledger.endOperation('closed', 'success')
    const report = await ledger.finalize('success', true)
    expect({
      status: report.status,
      operationCounts: report.operationCounts,
      errors: report.errors.map(({ code, message }) => ({ code, message })),
      events,
    }).toEqual(lifecycle.projection)
  })
})
