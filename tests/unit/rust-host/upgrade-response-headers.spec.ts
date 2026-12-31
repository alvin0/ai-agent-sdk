import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { openAiResponsesProtocol, openAiChatCompletionsProtocol } from '@alvin0/ai-agent-sdk-provider-openai'
import { anthropicMessagesProtocol } from '@alvin0/ai-agent-sdk-provider-anthropic'
import { geminiInteractionsProtocol } from '@alvin0/ai-agent-sdk-provider-gemini'
import { frames, protocols, type Protocol } from './upgrade-stream-pipeline-fixture'

function adapter(protocol: Protocol, records: unknown[]) {
  const defaults = {
    displayName: 'Sample', baseUrl: 'https://fixture.invalid', auth: { kind: 'none' as const },
    async fetch() {
      const headers = new Headers({
        'content-type': 'text/event-stream; charset=utf-8', 'x-request-id': 'req',
        'openai-organization': 'example', 'x-ratelimit-remaining-tokens': '5',
        'set-cookie': 'session=fixture', authorization: 'Bearer fixture', 'x-api-key': 'fixture',
      })
      headers.append('x-regions', 'us')
      headers.append('x-regions', 'eu')
      return new Response(frames(protocol).join(''), { headers })
    },
    responseLogger({ headers }: { headers: unknown }) { records.push(headers) },
  }
  switch (protocol) {
    case 'responses': return createHttpProvider({ ...defaults, protocol: openAiResponsesProtocol })
    case 'chat': return createHttpProvider({ ...defaults, protocol: openAiChatCompletionsProtocol })
    case 'anthropic': return createHttpProvider({ ...defaults, protocol: anthropicMessagesProtocol })
    case 'gemini': return createHttpProvider({ ...defaults, protocol: geminiInteractionsProtocol })
  }
}

async function capture(protocol: Protocol) {
  const records: unknown[] = []
  const model = adapter(protocol, records)
  const input = { provider: 'fixture', model: 'gpt-6-luna', messages: [createTextMessage('hello')] }
  for await (const _ of model.stream(input)) { /* consume the whole response */ }
  return [protocol, records]
}

async function sample() {
  return Promise.all(protocols.map(capture))
}

const parity = process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'
it('logs every SSE response header and redacts credentials on all built-in codecs', async () => {
  const fixture: unknown = JSON.parse(readFileSync(join(dirname(parity), 'response_headers.json'), 'utf8'))
  expect(await sample()).toEqual(fixture)
})

it('reports the partial response when an iterator is returned before the provider finishes', async () => {
  const records: unknown[] = []
  const provider = createHttpProvider({
    displayName: 'Chat', baseUrl: 'https://fixture.invalid', auth: { kind: 'none' },
    protocol: openAiChatCompletionsProtocol,
    async fetch() {
      const body = new ReadableStream({
        start(writer) {
          writer.enqueue(new TextEncoder().encode('data: {"choices":[{"index":0,"delta":{"content":"A"}}]}\n\n'))
        },
      })
      return new Response(body, { headers: { 'Content-Type': 'text/event-stream', 'x-partial': 'yes' } })
    },
    responseLogger(record) {
      records.push({ partial: record.headers['x-partial'], frames: record.frames.length })
    },
  })
  const input = { provider: 'fixture', model: 'gpt-6-luna', messages: [createTextMessage('hello')] }
  for await (const _ of provider.stream(input)) break
  expect(records).toEqual([{ partial: 'yes', frames: 1 }])
})
