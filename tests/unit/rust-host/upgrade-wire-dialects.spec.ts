import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { openAiResponsesProtocol, openAiChatCompletionsProtocol } from '@alvin0/ai-agent-sdk-provider-openai'
import { anthropicMessagesProtocol } from '@alvin0/ai-agent-sdk-provider-anthropic'
import { geminiInteractionsProtocol } from '@alvin0/ai-agent-sdk-provider-gemini'
import { frames, protocols, type Protocol } from './upgrade-stream-pipeline-fixture'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'wire_dialects.json')

function adapter(protocol: Protocol, fetch: typeof globalThis.fetch) {
  const defaults = {
    displayName: 'Sample', baseUrl: 'https://fixture.invalid/edge', fetch,
    auth: { kind: 'bearer' as const, token: 'fixture' },
  }
  switch (protocol) {
    case 'responses': return createHttpProvider({
      ...defaults, protocol: openAiResponsesProtocol,
      dialect: { maxOutputTokens: false, include: ['message.output_text.logprobs'], reasoningSummary: 'concise' },
    })
    case 'chat': return createHttpProvider({
      ...defaults, protocol: openAiChatCompletionsProtocol,
      dialect: {
        maxTokensField: false, systemRole: 'developer', streamUsage: false,
        path: '/custom/chat', promptCacheKey: 'fixture-key', reasoningFormat: 'deepseek',
      },
    })
    case 'anthropic': return createHttpProvider({
      ...defaults, protocol: anthropicMessagesProtocol,
      dialect: { promptCaching: true, promptCachingTtl: '1h', thinking: 'disabled', beta: ['one'] },
    })
    case 'gemini': return createHttpProvider({
      ...defaults, protocol: geminiInteractionsProtocol, dialect: { store: true, thinkingSummaries: 'none' },
    })
  }
}

async function run(protocol: Protocol) {
  const data = frames(protocol).join('')
  const calls: unknown[] = []
  const model = adapter(protocol, async (url, init) => {
    calls.push({
      path: new URL(String(url)).pathname, headers: Object.fromEntries(new Headers(init?.headers)),
      body: JSON.parse(String(init?.body)),
    })
    return new Response(data, { headers: { 'content-type': 'text/event-stream' } })
  })
  const events = []
  const input = { provider: 'fixture', model: 'gpt-6-luna', system: 'Test', maxTokens: 333,
    messages: [createTextMessage('hello')] }
  for await (const row of model.stream(input)) events.push(row)
  return { protocol, calls, data, events }
}

it('records wire dialects, paths, headers, budgets, caching and stream events', async () => {
  const rows = []
  for (const protocol of protocols) rows.push(await run(protocol))
  expect(rows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
