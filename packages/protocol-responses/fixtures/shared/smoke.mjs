import {
  openAiResponsesProtocol,
  serializeResponsesRequest,
  translateResponsesStream,
} from '@alvin0/ai-agent-sdk-protocol-responses'

async function* frames() {
  const frames = [
    { type: 'response.output_item.added', item: { id: 'm1', type: 'message' } },
    { type: 'response.output_text.delta', item_id: 'm1', delta: 'ok' },
    { type: 'response.output_item.done', item: {
      id: 'm1', type: 'message', content: [{ type: 'output_text', text: 'ok' }],
    } },
    {
      type: 'response.completed',
      response: {
        usage: {
          input_tokens: 10,
          input_tokens_details: { cached_tokens: 4 },
          output_tokens: 2,
          total_tokens: 12,
        },
      },
    },
  ]
  for (const frame of frames) yield { event: undefined, data: JSON.stringify(frame) }
  yield { event: undefined, get data() { throw new Error('Responses read past its terminal event') } }
}

export async function runPackedProtocolFixture() {
  const request = {
    options: { provider: 'packed', model: 'packed-model', messages: [] },
    maxTokens: 100,
  }
  const serialized = serializeResponsesRequest(request, openAiResponsesProtocol.defaultDialect)
  assertReplay(request)
  let usage
  let text = ''
  for await (const chunk of translateResponsesStream(frames(), 'Packed', request)) {
    if (chunk.type === 'usage') usage = chunk.usage
    if (chunk.type === 'text-delta') text += chunk.text
  }
  if (text !== 'ok') throw new Error(`Unexpected Responses text: ${JSON.stringify(text)}`)
  return {
    protocol: openAiResponsesProtocol.id,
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
  function part(name, phase, text) {
    return {
      type: 'text',
      get phase() { order.push(name + '-phase'); return phase },
      get text() { order.push(name + '-text'); return text },
    }
  }
  const assistant = { role: 'assistant', content: [
    part('a', 'commentary', 'first\ud800'),
    part('b', 'final-answer', 'final\udc00'),
    { type: 'tool-call', id: 'a', name: 'lookup', arguments: '{ "name": "\\udc00" }' },
    { type: 'text', text: 'last' },
  ] }
  const withHistory = { ...request, options: { ...request.options, messages: [assistant] } }
  const dialect = { ...openAiResponsesProtocol.defaultDialect, messagePhase: true }
  const wire = serializeResponsesRequest(withHistory, dialect)
  const expected = [
    {
      type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'first\ud800' }], phase: 'commentary',
    },
    {
      type: 'message', role: 'assistant',
      content: [{ type: 'output_text', text: 'final\udc00' }], phase: 'final_answer',
    },
    { type: 'function_call', call_id: 'a', name: 'lookup', arguments: '{ "name": "\\udc00" }' },
    { type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'last' }] },
  ]
  const trace = 'a-phase/a-phase/a-phase/a-text/b-phase/b-phase/b-phase/b-phase/b-text'
  if (order.join('/') !== trace || JSON.stringify(wire.input) !== JSON.stringify(expected)) {
    throw new Error('Responses changed phases, getter order, or Unicode')
  }
}
