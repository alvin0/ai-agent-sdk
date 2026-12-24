import { expect, it } from 'vitest'
import { requireRuntime, type Callback } from '../../packages/observability-browser/src/internal/rust-runtime.ts'
import fixture from '../fixtures/parity/observability-companions/indexeddb.json'

interface Usage { key: string; eventCount: number; totalBytes: number; nextOrder: number }
interface EventRecord { eventId: string; runId: string; sequence: number; priority: string; order: number; bytes: number; batchId?: string }
interface BatchRecord { batchId: string; eventIds: string[] }
type Item = typeof fixture.events[number]

it('replays IndexedDB decisions using the recorded TypeScript transaction sequence', async () => {
  const runtime = requireRuntime()
  const events = new Map<string, EventRecord>()
  const batches = new Map<string, BatchRecord>()
  let usage: Usage | undefined
  const identify = (item: Item) => runtime.policy<{ id: string }>('browser.identity', item)
  const task = (operation: string, input: unknown, effects: [string, Callback][]) =>
    runtime.task(operation, input, new Map<string, Callback>([
      ...effects,
      ['readBatch', id => batches.get(id as string)],
      ['readUsage', () => usage],
      ['readEvent', id => events.get(id as string)],
      ['reject', reason => {
        expect(reason).toBe('quota')
        throw { code: 'OBSERVABILITY_BROWSER_QUOTA',
          message: 'browser observation capacity contains only protected critical events' }
      }],
    ]))
  const stage = async (item: Item) => {
    await task('browser.stage', { identity: identify(item), payloadJson: JSON.stringify(item), maxEvents: 2, maxBytes: 1 << 26 }, [
      ['readStage', () => ({ sameId: events.get(item.eventId), usage })],
      ['evict', raw => {
        let next = raw as Usage
        const priority = runtime.policy<string[]>('browser.evictable', null)
        const ordered = [...events.values()].sort((a, b) => a.order - b.order)
        for (const value of priority) {
          const record = ordered.find(event => event.priority === value)
          if (!record) continue
          events.delete(record.eventId)
          next = runtime.policy('browser.evictionUsage', { usage: next, bytes: record.bytes })
          if (record.batchId !== undefined) {
            const batch = batches.get(record.batchId)!
            const remaining = runtime.policy<string[]>('browser.evictEvent', { eventIds: batch.eventIds, eventId: record.eventId })
            if (remaining.length === 0) batches.delete(record.batchId)
            else batch.eventIds = remaining
          }
          break
        }
        return next
      }],
      ['putStage', raw => {
        const result = raw as { event: EventRecord; usage: Usage }
        events.set(result.event.eventId, result.event)
        usage = result.usage
      }],
    ])
  }
  const actual = []
  for (const [operation, value, items] of fixture.steps) {
    let reply: unknown = null
    try {
      if (operation === 'stage') await stage(fixture.events[value as number]!)
      else if (operation === 'export') {
        const selected = (items as number[]).map(index => fixture.events[index]!)
        for (const item of selected) await stage(item)
        const iterator = selected.values()
        await task('browser.assign', { batchId: value, createdAt: fixture.createdAt }, [
          ['submitted', () => selected.map(item => identify(item).id)],
          ['nextIdentity', () => {
            const next = iterator.next()
            return next.done ? null : identify(next.value)
          }],
          ['putBatch', raw => {
            const batch = raw as BatchRecord
            batches.set(batch.batchId, batch)
            for (const id of batch.eventIds) events.get(id)!.batchId = batch.batchId
          }],
        ])
        reply = { batchId: value, accepted: true, retryable: false }
      } else {
        reply = await task('browser.ack', value, [
          ['deleteEvent', raw => {
            const [runId, sequence] = raw as [string, number]
            for (const event of events.values()) {
              if (event.runId === runId && event.sequence === sequence) events.delete(event.eventId)
            }
          }],
          ['commitAck', raw => {
            const result = raw as { batchId: string; usage: Usage }
            batches.delete(result.batchId)
            usage = result.usage
          }],
        ])
      }
    } catch (error) {
      reply = error
    }
    actual.push({
      reply,
      stats: { eventCount: usage?.eventCount ?? 0, totalBytes: usage?.totalBytes ?? 0, batchCount: batches.size },
      events: [...events.keys()], batches: [...batches.keys()],
    })
  }
  expect(actual).toEqual(fixture.expected)
})
