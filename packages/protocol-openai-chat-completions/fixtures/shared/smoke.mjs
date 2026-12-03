import {
  openAiChatCompletionsProtocol,
  serializeChatCompletionsRequest,
  translateChatCompletionsStream,
} from '@alvin0/ai-agent-sdk-protocol-openai-chat-completions'
async function* frames() {
  yield {
    event: undefined,
    data: JSON.stringify({
      choices: [{ index: 0, delta: { content: 'ok' }, finish_reason: null }],
      usage: null,
    }),
  }
  yield {
    event: undefined,
    data: JSON.stringify({
      choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
      usage: null,
    }),
  }
  // Usage arrives after the terminal finish, on a chunk with no choices.
  yield {
    event: undefined,
    data: JSON.stringify({
      choices: [],
      usage: {
        prompt_tokens: 10,
        prompt_tokens_details: { cached_tokens: 4 },
        completion_tokens: 2,
        total_tokens: 12,
      },
    }),
  }
  yield { event: undefined, data: '[DONE]' }
}
export async function runPackedProtocolFixture() {
  const request = {
    options: { provider: 'packed', model: 'packed-model', messages: [] },
    maxTokens: 100,
  }
  const serialized = serializeChatCompletionsRequest(
    request,
    openAiChatCompletionsProtocol.defaultDialect,
  )
  assertReplay(request)
  let usage
  let text = ''
  for await (const chunk of translateChatCompletionsStream(frames(), 'Packed')) {
    if (chunk.type === 'usage') usage = chunk.usage
    if (chunk.type === 'text-delta') text += chunk.text
  }
  if (text !== 'ok') throw new Error(`Unexpected Chat Completions text: ${JSON.stringify(text)}`)
  return {
    protocol: openAiChatCompletionsProtocol.id,
    model: serialized.model,
    inputTokens: usage?.inputTokens,
    outputTokens: usage?.outputTokens,
    totalTokens: usage?.totalTokens,
    buffer: typeof globalThis.Buffer,
    process: typeof globalThis.process,
  }
}

function assertReplay(request) {
  const order = []
  const assistant = { role: 'assistant', source: { kind: 'model' }, content: [
    { type: 'text', get text() {
      order.push('read')
      return { toString() { order.push('coerce'); return 'before' } }
    } },
    { type: 'tool-result', get toolCallId() { order.push('call'); return 'old' }, content: [] },
    { type: 'text', text: 'after\ud800' },
    { type: 'tool-call', id: 'next', name: 'lookup', arguments: '{ "name": "\\udc00" }' },
  ] }
  const withHistory = { ...request, options: { ...request.options, messages: [assistant] } }
  const wire = serializeChatCompletionsRequest(withHistory, openAiChatCompletionsProtocol.defaultDialect)
  const expected = [
    { role: 'assistant', content: 'before' },
    { role: 'tool', tool_call_id: 'old', content: '' },
    {
      role: 'assistant', content: 'after\ud800',
      tool_calls: [{ id: 'next', type: 'function', function: { name: 'lookup', arguments: '{ "name": "\\udc00" }' } }],
    },
  ]
  if (order.join('/') !== 'read/coerce/call' || JSON.stringify(wire.messages) !== JSON.stringify(expected)) {
    throw new Error('Chat Completions changed replay, coercion order, or Unicode')
  }
}
