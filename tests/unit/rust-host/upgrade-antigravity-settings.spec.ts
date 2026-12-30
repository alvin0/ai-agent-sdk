import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createAntigravityAuthorization } from '@alvin0/ai-agent-sdk-provider-antigravity'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'antigravity_settings.json')

it('rejects invalid browser settings before returning an Antigravity URL', async () => {
  const valid = { clientId: 'demo', redirectUri: 'http://localhost:51211/cb', authorizationUrl: 'https://demo.invalid' }
  const report = []
  for (const settings of [
    { ...valid, clientId: '' }, { ...valid, redirectUri: 'https://demo.invalid' },
    { ...valid, authorizationUrl: 'http://demo.invalid' }, { ...valid, authorizationUrl: 'not a URL' },
    { ...valid, authorizationUrl: 'https://test:fake@demo.invalid' }, { ...valid, redirectUri: 'not a URL' },
  ]) {
    try {
      await createAntigravityAuthorization(settings)
    } catch (error) {
      const { code, message, input } = error as Error & { code?: string, input?: string }
      const typeError = error instanceof TypeError
      report.push({ settings, code: code ?? null, message, typeError, input: input ?? null })
    }
  }
  expect(report).toHaveLength(6)
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
