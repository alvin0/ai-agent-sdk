import {
  anthropicMessagesProtocol,
  serializeAnthropicRequest,
  translateAnthropicStream,
} from '@alvin0/ai-agent-sdk-protocol-anthropic-messages'

async function* frames() {
  const values = [
    { type: 'message_start', message: { usage: { input_tokens: 6, cache_read_input_tokens: 4 } } },
    { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } },
    { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'ok' } },
    { type: 'content_block_stop', index: 0 },
    { type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 2 } },
    { type: 'message_stop' },
  ]
  for (const value of values) yield { event: undefined, data: JSON.stringify(value) }
}

export async function runPackedProtocolFixture() {
  const request = {
    options: { provider: 'packed', model: 'packed-model', messages: [] },
    maxTokens: 100,
  }
  const serialized = serializeAnthropicRequest(request, { budgets: {} })
  assertGroupMerge(request)
  let usage
  let text = ''
  for await (const chunk of translateAnthropicStream(frames(), 'Packed')) {
    if (chunk.type === 'usage') usage = chunk.usage
    if (chunk.type === 'text-delta') text += chunk.text
  }
  if (text !== 'ok') throw new Error(`Unexpected Anthropic text: ${JSON.stringify(text)}`)
  return {
    protocol: anthropicMessagesProtocol.id,
    model: serialized.model,
    inputTokens: usage?.inputTokens,
    outputTokens: usage?.outputTokens,
    totalTokens: usage?.totalTokens,
    buffer: typeof globalThis.Buffer,
    process: typeof globalThis.process,
  }
}

function assertGroupMerge(request) {
  const content = ['first', 'second\ud800', 'third'].map(text => ({ type: 'text', text }))
  const messages = content.map(block => ({ role: 'user', content: [block] }))
  const withHistory = { ...request, options: { ...request.options, messages } }
  const wire = serializeAnthropicRequest(withHistory, { budgets: {} })
  if (JSON.stringify(wire.messages) !== JSON.stringify([{ role: 'user', content }])) {
    throw new Error('Anthropic changed merged message content or Unicode')
  }
}
