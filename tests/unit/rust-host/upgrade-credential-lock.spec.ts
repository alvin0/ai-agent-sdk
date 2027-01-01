import { syncBuiltinESMExports } from 'node:module'
import fs, { mkdtemp, rm, stat } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it, vi } from 'vitest'
import type { SdkLogger } from '@alvin0/ai-agent-sdk-core/provider'

const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }
const operation = { signal: new AbortController().signal, logger }
const obtainedAt = '2026-01-01T00:00:00.000Z'
const codex = {
  auth_mode: 'chatgpt', loginId: 'fixture-login', OPENAI_API_KEY: null,
  tokens: {
    id_token: 'fixture-id', access_token: 'fixture-access', refresh_token: 'fixture-refresh', account_id: null,
  },
  last_refresh: obtainedAt,
}

function barrier() {
  let resolve!: () => void
  const promise = new Promise<void>(done => { resolve = done })
  return { promise, resolve }
}

it('waits for the outstanding writer open and removes its lock before reporting the deadline', async () => {
  const home = await mkdtemp(join(tmpdir(), 'credential-pending-lock-'))
  const path = join(home, 'fixture')
  const lock = path + '.lock'
  const open = fs.open
  const entered = barrier()
  const release = barrier()
  const trace: string[] = []
  const pending = vi.spyOn(fs, 'open').mockImplementation(async (name, flags, mode) => {
    if (name !== lock) return open(name, flags, mode)
    entered.resolve()
    await release.promise
    trace.push('open')
    return open(name, flags, mode)
  })
  syncBuiltinESMExports()
  try {
    // The filesystem adapter captures open when the module is loaded.
    const { fileCodexCredentialStore } = await import('@alvin0/ai-agent-sdk-auth-node/codex')
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const work = fileCodexCredentialStore(path).commit({ value: codex, expectedRevision: null }, operation).then(
      () => { trace.push('success') },
      (error: { code: string }) => { trace.push(error.code) },
    )
    await Promise.race([entered.promise, work])
    await vi.advanceTimersByTimeAsync(30_000)
    release.resolve()
    await work
    expect(trace).toEqual(['open', 'CODEX_CREDENTIAL_LOCK_TIMEOUT'])
    await expect(stat(lock)).rejects.toMatchObject({ code: 'ENOENT' })
    await expect(stat(path)).rejects.toMatchObject({ code: 'ENOENT' })
  } finally {
    release.resolve()
    pending.mockRestore()
    syncBuiltinESMExports()
    vi.useRealTimers()
    await rm(home, { recursive: true, force: true })
  }
})
