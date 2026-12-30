import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { envCredential } from '@alvin0/ai-agent-sdk-auth-node'
import { assertUsableApiKey, normalizeApiKey } from '@alvin0/ai-agent-sdk-core'

const folder = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(folder, 'environment_source.json')
const variable = 'SDK_PARITY_FIXTURE_T5_ENV_4912'
const NULL_LOGGER = Object.freeze({
  child: () => NULL_LOGGER,
  trace: () => undefined,
  debug: () => undefined,
  info: () => undefined,
  warn: () => undefined,
  error: () => undefined,
  fatal: () => undefined,
})

function failure(error: unknown) {
  if (!(error instanceof Error)) throw error
  const code = 'code' in error ? error.code : null
  return { code, message: error.message }
}

function validate(raw: string) {
  try {
    return { value: assertUsableApiKey(raw, 'demo', variable) }
  } catch (error) {
    return failure(error)
  }
}

async function resolve(handle: ReturnType<typeof envCredential>, raw: string | null) {
  vi.stubEnv(variable, raw ?? undefined)
  try {
    const options = { signal: new AbortController().signal, logger: NULL_LOGGER }
    return { raw, result: { value: await handle.resolve(options) } }
  } catch (error) {
    return { raw, result: failure(error) }
  }
}

it('resolves a fresh environment value on each request and validates transport characters separately', async () => {
  try {
    vi.stubEnv(variable, undefined)
    const source = envCredential(variable)
    const values = [null, '', '   ', ' one ', 'two', 'bad\nkey', 'nonascii🦋', '\uFEFFfixture-key\r', null]
    const resolutions = []
    for (const raw of values) resolutions.push(await resolve(source, raw))
    const checks = values.filter(raw => raw !== null).map(raw => ({
      raw, normalized: normalizeApiKey(raw), result: validate(raw),
    }))
    let invalid
    try { envCredential(' \t ') } catch (error) { invalid = failure(error) }
    const report = { id: source.id, resolutions, checks, invalid }
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    vi.unstubAllEnvs()
  }
})
