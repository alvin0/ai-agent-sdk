import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import type { SdkLogger } from "@alvin0/ai-agent-sdk-core/provider"
import { defineAgent, ModelRegistry, withRetry } from '@alvin0/ai-agent-sdk-core'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { createCopilotTokenCache } from '@alvin0/ai-agent-sdk-provider-copilot'
import { frames } from './upgrade-stream-pipeline-fixture'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'credentials.json')

it('records the shared refresh, the credential on each send and the refusal boundary', async () => {
  const trace: string[] = []
  const data = frames('responses').join('')
  let count = 0
  const cache = createCopilotTokenCache({
    now: () => 0, marginMs: 60_000,
    async fetch() {
      trace.push('refresh')
      count++
      return Response.json({ token: 'local-' + count, expires_at: count === 1 ? 30 : 3600 })
    },
  })
  const source = { file: { version: 1 as const, clientId: 'offline', github: { token: 'fixture' } },
    revision: '1', label: 'offline' }
  const statuses = [503, 200, 200, 401, 200]
  const logger: SdkLogger = {
    child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {},
  }
  const adapter = openAiAdapter({
    async apiKey(signal = new AbortController().signal) {
      trace.push('resolve')
      return (await cache.acquire(source, { signal, logger })).token
    },
    retryPolicy: { mode: 'normal', maxRetries: 1, retryableCodes: ['SERVER'],
      backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 } },
    async fetch(_url, init) {
      const status = statuses.shift() ?? 500
      trace.push(String(status) + ' ' + new Headers(init?.headers).get('authorization'))
      if (status !== 200) return new Response('{}', { status })
      return new Response(data, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const registry = new ModelRegistry()
  registry.registerAdapter(['openai'], withRetry(adapter))
  const agent = defineAgent({ id: 'agent', instructions: 'Test', provider: 'openai', model: 'gpt-6-luna' })
  for (let index = 0; index < 4; index++) {
    const session = agent.createSession({ registry })
    try {
      const result = await session.run('hello')
      const { reason } = result.outcome
      if (reason.kind === "error") trace.push(String(reason.failure.code), String(reason.failure.status))
      else trace.push(result.text, String(result.report.usage.reported.totalTokens))
    } finally { await session.close() }
  }
  expect({ data, trace }).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
