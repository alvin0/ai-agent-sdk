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
  assertVisibleGroupMerge(request)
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

function assertVisibleGroupMerge(request) {
  let observed
  class Group extends Array {
    constructor(length) {
      super(length)
      observed = this
    }
  }
  class Source extends Array {
    static get [Symbol.species]() { return Group }
  }
  const makeText = text => ({ type: 'text', text })
  const messages = [
    { role: 'user', content: new Source(makeText('first')) },
    { role: 'user', content: [makeText('second\ud800')] },
    { role: 'user', get content() {
      if (observed?.length !== 2) throw new Error('Anthropic deferred an observable group merge')
      return [makeText('third')]
    } },
  ]
  const withHistory = { ...request, options: { ...request.options, messages } }
  const wire = serializeAnthropicRequest(withHistory, { budgets: {} })
  if (wire.messages.length !== 1 || wire.messages[0].content !== observed || observed.length !== 3) {
    throw new Error('Anthropic changed an externally observable merge array')
  }
}
