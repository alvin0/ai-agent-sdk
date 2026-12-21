import { mkdtemp, readFile, realpath, rm, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { atomicWriteJson, ensureSafeRoot, openExclusiveFile } from '../../packages/observability-node/src/common/safe-filesystem.ts'
import fixture from '../fixtures/parity/observability-companions/journal-filesystem.json'

async function failure(action: () => Promise<unknown>) {
  try { await action() }
  catch (error) {
    const { name, message, code, cause } = error as Error & { code?: string; cause?: { code?: string } }
    return { name, message, code, causeCode: cause?.code }
  }
  throw new Error('expected the filesystem operation to fail')
}

it('replays the TypeScript journal filesystem outcomes', async () => {
  const temporary = await mkdtemp(join(tmpdir(), 'journal-fs-parity-'))
  try {
    const requested = join(temporary, 'new', 'journal')
    const root = await ensureSafeRoot(requested)
    expect(root).toBe(await realpath(requested))
    const handle = await openExclusiveFile(root, fixture.segment)
    await handle.close()
    await atomicWriteJson(root, fixture.target, { old: true })
    await atomicWriteJson(root, fixture.target, fixture.value)
    const target = join(root, fixture.target)
    expect(await readFile(target, 'utf8')).toBe(fixture.expected.content)
    if (process.platform !== 'win32') {
      expect((await stat(root)).mode & 0o777).toBe(fixture.expected.rootMode)
      expect((await stat(target)).mode & 0o777).toBe(fixture.expected.fileMode)
    }

    const occupied = join(temporary, 'not-a-directory')
    await writeFile(occupied, '')
    expect(await failure(() => openExclusiveFile(root, fixture.segment))).toEqual(fixture.expected.duplicate)
    expect(await failure(() => ensureSafeRoot('  '))).toEqual(fixture.expected.blankRoot)
    expect(await failure(() => ensureSafeRoot(occupied))).toEqual(fixture.expected.occupiedRoot)
    expect(await failure(() => openExclusiveFile(root, '../outside'))).toEqual(fixture.expected.unsafeSegment)
    expect(await failure(() => atomicWriteJson(root, '../outside', fixture.value))).toEqual(fixture.expected.unsafeTarget)
  } finally {
    await rm(temporary, { recursive: true, force: true })
  }
})
