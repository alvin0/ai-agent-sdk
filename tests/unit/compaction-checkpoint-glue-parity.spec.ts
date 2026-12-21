import { expect, it, vi } from 'vitest'
import { appendCheckpoint } from '../../packages/core/src/agent/memory/compaction-checkpoint.ts'
import fixture from '../fixtures/parity/memory/checkpoint-glue.json'

it.each(fixture.rows)('replays compaction checkpoint batches recorded from TypeScript', row => {
  vi.useFakeTimers()
  try {
    vi.setSystemTime(new Date(fixture.at))
    const appendBatch = vi.fn()
    const history = { appendBatch } as unknown as Parameters<typeof appendCheckpoint>[0]
    const checkpoint = fixture.checkpoint as unknown as Parameters<typeof appendCheckpoint>[1]
    appendCheckpoint(history, checkpoint, row.input as Parameters<typeof appendCheckpoint>[2])
    expect(appendBatch).toHaveBeenCalledExactlyOnceWith(row.writes)
    expect(appendBatch.mock.calls[0]?.[0][1]?.event.message).toBe(checkpoint)
  } finally {
    vi.useRealTimers()
  }
})
