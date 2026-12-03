import { journalFailure } from './errors.ts'
import type { SegmentState } from './types.ts'

export async function appendJournalLine(
  segment: SegmentState, line: string, invalidateWriter: (error: Error) => void,
): Promise<void> {
  const buffer = Buffer.from(line, 'utf8')
  try {
    // Windows append-only handles cannot truncate. Explicit offsets also let retries
    // resume at the committed size after a partial write has been truncated.
    let offset = 0
    while (offset < buffer.length) {
      const { bytesWritten } = await segment.handle.write(
        buffer, offset, buffer.length - offset, segment.bytes + offset,
      )
      if (bytesWritten === 0) throw journalFailure('io', 'journal append made no progress')
      offset += bytesWritten
    }
  }
  catch (writeError) {
    try {
      await segment.handle.truncate(segment.bytes)
      await segment.handle.datasync()
    } catch (rollbackError) {
      const failure = journalFailure('io', 'journal append rollback failed', rollbackError)
      invalidateWriter(failure)
      throw failure
    }
    throw writeError
  }
}
