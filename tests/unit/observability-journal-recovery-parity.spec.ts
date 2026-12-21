import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { recoverJournal } from '../../packages/observability-node/src/journal/recovery.ts'
import { readRuntimeJournal } from '../../packages/observability-node/src/journal/runtime-recovery.ts'
import fixtures from '../fixtures/parity/observability-companions/recovery.json'

it.each(fixtures)('replays journal recovery (runtime $runtime, mid-file corruption $midFile)', async fixture => {
  const root = await mkdtemp(join(tmpdir(), 'journal-recovery-parity-'))
  try {
    await Promise.all(Object.entries(fixture.layout).map(([name, data]) => writeFile(join(root, name), data)))
    const recovery = fixture.runtime ? readRuntimeJournal(root) : recoverJournal(root)
    const expected = fixture.expected
    if ('code' in expected) {
      await expect(recovery).rejects.toMatchObject({
        code: expected.code, message: expected.message, cause: { message: expected.cause },
      })
    } else {
      const result = await recovery
      expect({
        records: result.records.map(({ segment, line }) => [segment, line - 1]),
        truncatedSegments: result.truncatedSegments,
        quarantinedSegments: result.quarantinedSegments.map(name => name.split('.corrupt-')[0]),
      }).toEqual(expected)
    }
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
