import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { JsonlObservationJournalExporter } from '../../../packages/observability-node/src/journal.ts'
import { batch, event, type JournalFileHandle } from '../observability-journal-fixtures.ts'

it('reports a failed append only after rollback and allows the next append at the committed offset', async () => {
  const rootDir = await mkdtemp(join(tmpdir(), 'sdk-write-completion-'))
  const journal = new JsonlObservationJournalExporter({ rootDir, mode: 'audit' })
  const signal = new AbortController().signal
  try {
    const before = event(1)
    const next = event(3)
    await journal.export(batch('committed', [before]), signal)
    const handle = Reflect.get(journal, 'current').handle as JournalFileHandle
    const size = (await handle.stat()).size
    const write = handle.write.bind(handle)
    const truncate = handle.truncate.bind(handle)
    const sync = handle.datasync.bind(handle)
    const failure = Object.assign(new Error('file too large'), { code: 'EFBIG' })
    const calls: unknown[] = []
    vi.spyOn(handle, 'write').mockImplementationOnce(async (buffer, offset, _length, position) => {
      calls.push(['write', position - size])
      return write(buffer, offset, 24, position)
    }).mockImplementationOnce(async (_buffer, _offset, _length, position) => {
      calls.push(['fail', position - size])
      throw failure
    })
    vi.spyOn(handle, 'truncate').mockImplementationOnce(async length => {
      calls.push(['truncate', length === size])
      await truncate(length)
    })
    vi.spyOn(handle, 'datasync').mockImplementationOnce(async () => {
      await sync()
      calls.push('synced')
    })
    await expect(journal.export(batch('failed', [event(2)]), signal)).rejects.toBe(failure)
    expect(calls).toEqual([['write', 0], ['fail', 24], ['truncate', true], 'synced'])
    expect((await handle.stat()).size).toBe(size)
    await journal.export(batch('next', [next]), signal)
    const recovered = await journal.recover()
    expect(recovered.records.map(record => record.event)).toEqual([before, next])
    expect(recovered.truncatedSegments).toEqual([])
  } finally {
    vi.restoreAllMocks()
    await journal.shutdown(signal)
    await rm(rootDir, { recursive: true, force: true })
  }
})
