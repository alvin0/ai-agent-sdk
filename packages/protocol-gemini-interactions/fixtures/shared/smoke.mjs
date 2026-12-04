import { ModelError } from '@alvin0/ai-agent-sdk-core'
import {
  geminiInteractionsProtocol,
  serializeGeminiInteractionsRequest,
  translateGeminiInteractionsStream,
} from '@alvin0/ai-agent-sdk-protocol-gemini-interactions'

async function* frames() {
  const frames = [
    { event_type: 'step.start', index: 0, step: { type: 'model_output' } },
    { event_type: 'step.delta', index: 0, delta: { type: 'text', text: 'ok' } },
    { event_type: 'step.stop', index: 0 },
    {
      event_type: 'interaction.completed',
      interaction: {
        status: 'completed',
        usage: {
          total_input_tokens: 10,
          total_cached_tokens: 4,
          total_output_tokens: 2,
          total_tokens: 12,
        },
      },
    },
  ]
  for (const frame of frames) yield { event: frame.event_type, data: JSON.stringify(frame) }
}

export async function runPackedProtocolFixture() {
  const request = {
    options: { provider: 'packed', model: 'packed-model', messages: [] },
    maxTokens: 100,
  }
  const serialized = serializeGeminiInteractionsRequest(
    request,
    geminiInteractionsProtocol.defaultDialect,
  )
  assertReplay(request)
  assertRepeatedPlans(request)
  assertArgumentsError(request)
  let usage
  let text = ''
  for await (const chunk of translateGeminiInteractionsStream(frames(), 'Packed', request)) {
    if (chunk.type === 'usage') usage = chunk.usage
    if (chunk.type === 'text-delta') text += chunk.text
  }
  if (text !== 'ok') throw new Error(`Unexpected Gemini text: ${JSON.stringify(text)}`)
  return {
    protocol: geminiInteractionsProtocol.id,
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
  const discriminators = ['unknown', 'unknown', 'image', 'text']
  const block = {
    get type() { order.push('type'); return discriminators.shift() },
    get text() { order.push('text'); return 'first\ud800' },
  }
  const assistant = { role: 'assistant', content: [
    block,
    { type: 'tool-call', id: 'a', name: 'lookup', arguments: '{"name":"\\udc00"}' },
    { type: 'text', text: 'last' },
  ] }
  const withHistory = { ...request, options: { ...request.options, messages: [assistant] } }
  const wire = serializeGeminiInteractionsRequest(withHistory, geminiInteractionsProtocol.defaultDialect)
  const expected = [
    { type: 'model_output', content: [{ type: 'text', text: 'first\ud800' }] },
    { type: 'function_call', id: 'a', name: 'lookup', arguments: { name: '\udc00' } },
    { type: 'model_output', content: [{ type: 'text', text: 'last' }] },
  ]
  if (order.join('/') !== 'type/type/type/type/text' || JSON.stringify(wire.input) !== JSON.stringify(expected)) {
    throw new Error('Gemini changed replay grouping, discriminator reads, or Unicode')
  }
}

function assertArgumentsError(request) {
  const messages = [{ role: 'assistant', content: [
    { type: 'tool-call', id: 'broken', name: 'lookup', arguments: '{ invalid' },
  ] }]
  const withHistory = { ...request, options: { ...request.options, messages } }
  try {
    serializeGeminiInteractionsRequest(withHistory, geminiInteractionsProtocol.defaultDialect)
  } catch (error) {
    if (error instanceof ModelError && error.code === 'INVALID_REQUEST' && error.cause instanceof SyntaxError) return
    throw error
  }
  throw new Error('Gemini accepted an invalid tool request')
}

function assertRepeatedPlans(request) {
  const messages = []
  const expected = []
  const output = (...content) => ({ type: 'model_output', content })
  const wireCall = call => ({ type: 'function_call', id: call.id, name: call.name, arguments: {} })
  for (const sequence of ['first', 'second']) {
    const text = { type: 'text', text: sequence }
    const detail = { type: 'text', text: `${sequence}-detail` }
    const call = { type: 'tool-call', id: sequence, name: 'lookup', arguments: '{}' }
    const other = { ...call, id: `${sequence}-other` }
    for (const content of [[text, detail], [text, call], [other, text], [call, other]]) {
      messages.push({ role: 'assistant', content })
    }
    expected.push(
      output(text, detail), output(text), wireCall(call),
      wireCall(other), output(text), wireCall(call), wireCall(other),
    )
  }
  const withHistory = { ...request, options: { ...request.options, messages } }
  const wire = serializeGeminiInteractionsRequest(withHistory, geminiInteractionsProtocol.defaultDialect)
  if (JSON.stringify(wire.input) !== JSON.stringify(expected)) {
    throw new Error('Gemini changed repeated two-record plans or reused earlier payloads')
  }
}
