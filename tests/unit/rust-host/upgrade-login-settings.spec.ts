import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createBrowserAuthorization } from '@alvin0/ai-agent-sdk-provider-codex'
import {
  exchangeCopilotToken, memoryCopilotCredentialStore, runCopilotDeviceLogin,
} from '@alvin0/ai-agent-sdk-provider-copilot'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'login_settings.json')

async function refusal(action: () => Promise<unknown>) {
  try {
    await action()
  } catch (error) {
    const { code, message } = error as { code?: string, message: string }
    return { code: code ?? null, message }
  }
  throw new Error('login configuration accepted')
}

it('refuses invalid OAuth and API origins before network or credential work', async () => {
  let sends = 0
  const fetch = async () => { sends++; return new Response(null, { status: 500 }) }
  const report = []
  for (const url of ['://bad url', 'https://sample:secret@offline.invalid', 'http://insecure.invalid']) {
    const codex = await refusal(() => createBrowserAuthorization({ issuer: url }))
    const store = memoryCopilotCredentialStore()
    const device = await refusal(() => runCopilotDeviceLogin(store, { oauthIssuer: url, fetch }))
    const api = await refusal(() => exchangeCopilotToken({ token: 'fixture' }, { githubApiBaseUrl: url, fetch }))
    report.push({ url, codex, device, api })
  }
  expect(sends).toBe(0)
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
