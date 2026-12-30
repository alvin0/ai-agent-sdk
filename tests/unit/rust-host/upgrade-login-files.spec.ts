import { readFileSync } from 'node:fs'
import { mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import type { CredentialStore, SdkLogger } from '@alvin0/ai-agent-sdk-core/provider'
import {
  antigravityAccountAuthPath, resolveAntigravityAuthPath, fileAntigravityCredentialStore,
} from '@alvin0/ai-agent-sdk-auth-node/antigravity'
import {
  codexAccountAuthPath, resolveCodexAuthPath, fileCodexCredentialStore,
} from '@alvin0/ai-agent-sdk-auth-node/codex'
import {
  copilotAccountAuthPath, resolveCopilotAuthPath, fileCopilotCredentialStore,
} from '@alvin0/ai-agent-sdk-auth-node/copilot'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'login_files.json')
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
const copilot = {
  version: 1 as const, github: { token: 'fixture-grant', scope: 'read:user' }, clientId: 'fixture', obtainedAt,
}
const antigravity = {
  version: 1 as const, clientId: 'fixture', projectId: 'offline', obtainedAt,
  tokens: { access_token: 'fixture-token', refresh_token: 'fixture-refresh', expires_at: 2010000000000 },
}

async function roundTrip<T>(home: string, id: string, value: T, open: (path: string) => CredentialStore<T>) {
  const path = join(home, id, 'auth.json')
  const store = open(path)
  const initial = await store.commit({ value, expectedRevision: null }, operation)
  const text = await readFile(path, 'utf8')
  const record = await store.read(operation)
  expect(record).toEqual({ value, revision: initial.revision })
  if (process.platform !== 'win32') {
    expect((await stat(path)).mode & 0o777).toBe(0o600)
    expect((await stat(dirname(path))).mode & 0o777).toBe(0o700)
  }
  const conflict = await open(path).commit({ value, expectedRevision: null }, operation).then(
    () => 'unexpected success', (error: { code: string }) => error.code)
  expect(conflict).toBe(id.toUpperCase() + '_CREDENTIAL_REVISION_CONFLICT')
  expect(await readFile(path, 'utf8')).toBe(text)
  return { id, record, text, conflict }
}

it('records the exact login document bytes, revision, permissions and conflicting create', async () => {
  const home = await mkdtemp(join(tmpdir(), 'credential-fixture-'))
  vi.stubEnv('HOME', home)
  try {
    const rows = [
      await roundTrip(home, 'codex', codex, fileCodexCredentialStore),
      await roundTrip(home, 'copilot', copilot, fileCopilotCredentialStore),
      await roundTrip(home, 'antigravity', antigravity, fileAntigravityCredentialStore),
    ]
    expect(rows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    vi.unstubAllEnvs()
    await rm(home, { recursive: true, force: true })
  }
})

it('refuses malformed and oversized grants before replacing them', async () => {
  const home = await mkdtemp(join(tmpdir(), 'bad-login-'))
  vi.stubEnv('HOME', home)
  try {
    const path = join(home, 'auth.json')
    const store = fileCodexCredentialStore(path)
    for (const [bytes, message] of [
      ['{', 'Codex credential file is not valid JSON; delete it and log in again'],
      [' '.repeat(1048577), 'Codex credential file exceeds the 1 MiB limit'],
    ] as const) {
      await writeFile(path, bytes, { mode: 0o600 })
      const error = { code: 'INVALID_CREDENTIAL', message }
      await expect(store.read(operation)).rejects.toMatchObject(error)
      await expect(store.commit({ expectedRevision: null, value: codex }, operation)).rejects.toMatchObject(error)
      expect(await readFile(path, 'utf8')).toBe(bytes)
    }
  } finally {
    vi.unstubAllEnvs()
    await rm(home, { recursive: true, force: true })
  }
})

it('resolves project, environment and account names without opening a store', () => {
  const cwd = tmpdir()
  for (const [id, resolve, account] of [
    ['codex', resolveCodexAuthPath, codexAccountAuthPath],
    ['copilot', resolveCopilotAuthPath, copilotAccountAuthPath],
    ['antigravity', resolveAntigravityAuthPath, antigravityAccountAuthPath],
  ] as const) {
    const variable = 'AI_AGENT_SDK_' + id.toUpperCase() + '_AUTH'
    const env = { [variable]: 'env.json' }
    expect(resolve(undefined, { cwd, env: {} })).toBe(join(cwd, '.providers', '.' + id, 'auth.json'))
    expect(resolve(' \t', { cwd, env })).toBe(join(cwd, 'env.json'))
    expect(resolve('explicit.json', { cwd, env })).toBe(join(cwd, 'explicit.json'))
    expect(account('account-1')).toBe('.providers/.' + id + '/accounts/account-1.json')
    expect(() => account('bad..name')).toThrow('account name "bad..name" must be 1-64 letters, digits')
  }
})

it('reads the rotated bytes emitted by the Rust login store and accepts its revision', async () => {
  const home = await mkdtemp(join(tmpdir(), 'credential-rotation-'))
  vi.stubEnv('HOME', home)
  try {
    const rotations = join(dirname(fixture), 'login_rotations.json')
    const rows: { id: string, text: string, record: { revision: string } }[] =
      JSON.parse(readFileSync(rotations, 'utf8'))
    expect(rows.map(row => row.id)).toEqual(['codex', 'copilot', 'antigravity'])
    for (const { id, text, record } of rows) {
      const path = join(home, id + '.json')
      await writeFile(path, text, { mode: 0o600 })
      if (id === 'codex') await replace(fileCodexCredentialStore(path), record, codex)
      if (id === 'copilot') await replace(fileCopilotCredentialStore(path), record, copilot)
      if (id === 'antigravity') await replace(fileAntigravityCredentialStore(path), record, antigravity)
    }
  } finally {
    vi.unstubAllEnvs()
    await rm(home, { recursive: true, force: true })
  }
})

async function replace<T>(store: CredentialStore<T>, record: { revision: string }, value: T) {
  expect(await store.read(operation)).toEqual(record)
  await store.commit({ value, expectedRevision: record.revision }, operation)
  expect((await store.read(operation))?.value).toEqual(value)
}
