import { mkdtemp, readFile, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileCodexCredentialStore } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { expect, it } from 'vitest'
import { RecordingLogger } from './fixtures/integration-logger.ts'
import fixture from '../fixtures/parity/auth-node/codex-file.json' with { type: 'json' }

it('replays the TypeScript Codex credential file and revision history', async () => {
  const root = await mkdtemp(join(tmpdir(), 'sdk-auth-parity-'))
  try {
    const path = join(root, 'fixture.json')
    const store = fileCodexCredentialStore(path)
    const options = { signal: new AbortController().signal, logger: new RecordingLogger() }
    const input = { value: fixture.value, expectedRevision: null }
    expect(await store.read(options) ?? null).toEqual(fixture.initial)
    expect(await store.commit(input, options)).toEqual(fixture.written)
    expect(await store.read(options)).toEqual(fixture.read)
    expect(await readFile(path, 'utf8')).toEqual(fixture.encoded)
    await expect(store.commit(input, options)).rejects.toMatchObject(fixture.conflict)
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
