import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { type GenerateOptions, type MessageId, type ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import * as chat from '../../../packages/protocol-openai-chat-completions/src/index.ts'
import { anthropicMessagesProtocol } from '@alvin0/ai-agent-sdk-protocol-anthropic-messages'
import { geminiInteractionsProtocol } from '@alvin0/ai-agent-sdk-protocol-gemini-interactions'
import { frames, type Protocol } from './upgrade-stream-pipeline-fixture'

const model = 'gpt-6-luna'
const toolCallId = 'c1' as ToolCallId
const options: GenerateOptions = {
  provider: 'offline', model,
  messages: [
    { id: 'q' as MessageId, role: 'user', source: { kind: 'user' }, content: [
      { type: 'text', text: 'Name it' },
      { type: 'image', source: { kind: 'base64', mediaType: 'image/png', data: 'AQID' } },
    ] },
    { id: 'a' as MessageId, role: 'assistant', source: { kind: 'model', provider: 'offline', model }, content: [
      { type: 'tool-call', name: 'identify', id: toolCallId, arguments: '{ "key": [3, 1] }' },
    ] },
    { id: 'r' as MessageId, role: 'user', source: { kind: 'tool', callId: toolCallId }, content: [
      { type: 'tool-result', toolCallId, isError: false, content: [{ type: 'text', text: 'tree' }] },
    ] },
  ],
}
const request = { options, maxTokens: 300, model: { provider: 'offline', id: model, name: 'Fixture' } }

function event(frame: string) {
  return { event: /^event: (.+)/.exec(frame)?.[1], data: frame.split('data: ')[1]!.trim() }
}
async function* source(rows: ReturnType<typeof event>[]) {
  yield* rows
}
async function sample<D extends object>(name: Protocol, codec: chat.ProtocolDefinition<D>) {
  const dialect = codec.defaultDialect
  const events = frames(name).map(event)
  const chunks = []
  for await (const chunk of codec.translate(source(events), request, 'Fixture')) chunks.push(chunk)
  return {
    id: codec.id, dialect, path: codec.endpointPath(request, dialect), headers: codec.protocolHeaders?.(dialect) ?? {},
    body: await codec.serialize(request, dialect), events, chunks,
  }
}
function failures() {
  const headers = new Headers({ 'Retry-After': '12', 'X-Request-Id': 'trace' })
  const body = '{"error":{"message":"slow down","type":"limit","description":"retry"}}'
  const error = chat.chatCompletionsHttpError({ status: 429, body, headers, displayName: 'Fixture' })
  const stream = chat.chatCompletionsStreamError({ message: 'bad', code: 'input' }, 'Fixture')
  const transport = chat.chatCompletionsTransportError(new Error('connection'), 'fallback')
  return {
    parsed: chat.parseChatCompletionsErrorBody(body), code: chat.chatCompletionsErrorCode(429),
    retry: chat.chatCompletionsRetryAfterMs('12'), requestId: chat.chatCompletionsRequestId(headers),
    filtered: chat.isContentFilteredError('content_policy_violation'),
    answer: chat.jsonAnswerFromReasoning('{"ok":true}'),
    errors: [error, stream, transport].map(e => [e.code, e.message]),
  }
}

it('serializes multimodal tool replay and translates recorded SSE events without HTTP', async () => {
  const report = {
    request, failures: failures(),
    responses: await sample('responses', openAiResponsesProtocol),
    chat: await sample('chat', chat.createOpenAiChatCompletionsProtocol({ thinkTags: false })),
    anthropic: await sample('anthropic', anthropicMessagesProtocol),
    gemini: await sample('gemini', geminiInteractionsProtocol),
  }
  const file = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'offline_codecs.json')
  expect(JSON.parse(JSON.stringify(report))).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
