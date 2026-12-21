import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { generateCodexImage, getCodexUsage, memoryCodexCredentialStore } from '@alvin0/ai-agent-sdk-provider-codex'
import { PNG } from './fixtures/codex-images.ts'
import { authFile } from './fixtures/codex-usage.ts'

const recording = new URL('../fixtures/parity/provider-codex/standalone.json', import.meta.url)

it('replays standalone Codex request bytes and endpoint outcomes', async () => {
  const records = []
  for (const image of [false, true]) {
    for (const [status, response] of [[200, image
      ? JSON.stringify({ created: 1, data: [{ b64_json: PNG, generation_id: 'fixture-id' }] })
      : '{"plan_type":"plus"}'], [200, '<html>'], [307, ''], [403, 'private fixture body']] as const) {
      const authStore = memoryCodexCredentialStore(authFile())
      const requests: unknown[] = []
      const fetch: typeof globalThis.fetch = async (input, init) => {
        requests.push({ url: String(input), method: init?.method ?? 'GET', body: init?.body ?? null })
        return new Response(response, { status })
      }
      const common = { authStore, fetch, baseUrl: 'https://fixture.invalid/v1' }
      let result: unknown
      try {
        if (image) {
          result = await generateCodexImage({ ...common, prompt: 'Draw a circle.', model: 'fixture-image-model' })
        } else {
          const { observedAt: _observedAt, ...usage } = await getCodexUsage(common)
          result = usage
        }
      } catch (error) {
        const fault = error as Error & { code: string; status?: number }
        result = { name: fault.name, code: fault.code, message: fault.message, status: fault.status ?? null }
      }
      records.push({ image, status, response, requests, result })
    }
  }
  expect(records).toEqual(JSON.parse(readFileSync(recording, 'utf8')))
})
