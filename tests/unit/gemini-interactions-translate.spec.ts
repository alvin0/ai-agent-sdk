import { describe, expect, it } from 'vitest'
import { validateUsageCounters } from '@alvin0/ai-agent-sdk-core'
import {
  translateGeminiInteractionsStream,
  type ProtocolSseEvent,
} from '@alvin0/ai-agent-sdk-protocol-gemini-interactions'

async function* events(values: readonly object[]): AsyncIterable<ProtocolSseEvent> {
  for (const value of values) yield { event: undefined, data: JSON.stringify(value) }
}

async function translate(values: readonly object[]) {
  const chunks = []
  for await (const chunk of translateGeminiInteractionsStream(events(values), 'Gemini test')) {
    chunks.push(chunk)
  }
  return chunks
}

describe('Gemini Interactions SSE translation', () => {
  it('streams text, preserves thought signature, and reports disjoint usage', async () => {
    const chunks = await translate([
      { event_type: 'interaction.created', interaction: { status: 'in_progress' } },
      { event_type: 'step.start', index: 0, step: { type: 'thought' } },
      { event_type: 'step.delta', index: 0, delta: { type: 'thought_signature', signature: 'sig_1' } },
      { event_type: 'step.delta', index: 0, delta: {
        type: 'thought_summary', content: { type: 'text', text: 'Checking.' },
      } },
      { event_type: 'step.stop', index: 0 },
      { event_type: 'step.start', index: 1, step: { type: 'model_output' } },
      { event_type: 'step.delta', index: 1, delta: { type: 'text', text: 'Hello' } },
      { event_type: 'step.delta', index: 1, delta: { type: 'text', text: ' world' } },
      { event_type: 'step.stop', index: 1 },
      { event_type: 'interaction.completed', interaction: {
        status: 'completed',
        usage: {
          total_input_tokens: 10, total_cached_tokens: 4,
          total_output_tokens: 2, total_thought_tokens: 3, total_tokens: 15,
        },
      } },
    ])
    expect(chunks).toContainEqual({
      type: 'block-end', index: 0,
      block: {
        type: 'reasoning', text: 'Checking.', kind: 'summary',
        providerState: {
          signature: 'sig_1', summary: [{ type: 'text', text: 'Checking.' }],
        },
      },
    })
    expect(chunks).toContainEqual({
      type: 'block-end', index: 1, block: { type: 'text', text: 'Hello world' },
    })
    const usage = chunks.find(chunk => chunk.type === 'usage')?.usage
    expect(usage).toEqual({
      inputTokens: 6, cacheReadTokens: 4, outputTokens: 5,
      reasoningTokens: 3, totalTokens: 15,
    })
    expect(validateUsageCounters(usage, true).complete).toBe(true)
    expect(chunks.at(-1)).toEqual({ type: 'finish', reason: { kind: 'stop' } })
  })

  it('accumulates streamed function arguments and terminates for tool calls', async () => {
    const chunks = await translate([
      { event_type: 'step.start', index: 7, step: {
        type: 'function_call', id: 'call_7', name: 'weather', arguments: {},
      } },
      { event_type: 'step.delta', index: 7, delta: { type: 'arguments_delta', arguments: '{"city":' } },
      { event_type: 'step.delta', index: 7, delta: { type: 'arguments_delta', arguments: '"Hanoi"}' } },
      { event_type: 'step.stop', index: 7 },
      { event_type: 'interaction.completed', interaction: { status: 'requires_action' } },
    ])
    expect(chunks).toContainEqual({
      type: 'block-end', index: 0,
      block: { type: 'tool-call', id: 'call_7', name: 'weather', arguments: '{"city":"Hanoi"}' },
    })
    expect(chunks.at(-1)).toEqual({ type: 'finish', reason: { kind: 'tool-calls' } })
  })

  it('uses initial model-output content and URL annotations', async () => {
    const chunks = await translate([
      { event_type: 'step.start', index: 0, step: {
        type: 'model_output',
        content: [{
          type: 'text', text: 'Source', annotations: [{
            type: 'url_citation', url: 'https://example.com', title: 'Example',
            start_index: 0, end_index: 6,
          }],
        }],
      } },
      { event_type: 'step.stop', index: 0 },
      { event_type: 'interaction.completed', interaction: { status: 'completed' } },
    ])
    expect(chunks).toContainEqual({
      type: 'block-end', index: 0,
      block: {
        type: 'text', text: 'Source', annotations: [{
          type: 'url-citation', url: 'https://example.com', title: 'Example',
          startIndex: 0, endIndex: 6,
          providerState: {
            type: 'url_citation', url: 'https://example.com', title: 'Example',
            start_index: 0, end_index: 6,
          },
        }],
      },
    })
  })

  it('keeps mixed wire indices distinct and closes remaining steps in arrival order', async () => {
    const image = { type: 'image', uri: 'files/thought-image' }
    const chunks = await translate([
      { event_type: 'step.start', index: 8, step: { type: 'function_call\0' } },
      { event_type: 'step.start', index: 8, step: { type: 'thought', summary: [image] } },
      { event_type: 'step.start', index: '8', step: { type: 'model_output' } },
      { event_type: 'step.start', index: 8, step: null },
      { event_type: 'step.delta', index: 8, delta: { type: 'thought_signature', signature: 'opaque\ud800' } },
      { event_type: 'step.delta', index: '8', delta: { type: 'text\0', text: 'ignored' } },
      { event_type: 'step.delta', index: '8', delta: { type: 'text', text: 'visible\ud800' } },
      { event_type: 'interaction.completed', interaction: { status: 'incomplete' } },
    ])
    expect(chunks).toEqual([
      { type: 'block-start', index: 1, blockType: 'reasoning' },
      { type: 'block-start', index: 2, blockType: 'text' },
      { type: 'text-delta', index: 2, text: 'visible\ud800' },
      { type: 'block-end', index: 1, block: {
        type: 'reasoning', kind: 'summary', text: '',
        providerState: { summary: [image], signature: 'opaque\ud800' },
      } },
      { type: 'block-end', index: 2, block: { type: 'text', text: 'visible\ud800' } },
      { type: 'finish', reason: { kind: 'max-tokens' } },
    ])
  })

  it('isolates cached delta actions by step kind and reopens the same opaque wire index', async () => {
    const opaque = 'step-\ud800'
    const other = 'step-\ufffd'
    const chunks = await translate([
      { event_type: 'step.start', index: opaque, step: { type: 'model_output' } },
      { event_type: 'step.delta', index: opaque, delta: { type: 'text', text: 'first' } },
      { event_type: 'step.start', index: other, step: { type: 'thought' } },
      { event_type: 'step.delta', index: other, delta: { type: 'text', text: 'ignored' } },
      { event_type: 'step.stop', index: opaque },
      { event_type: 'step.start', index: opaque, step: { type: 'model_output' } },
      { event_type: 'step.delta', index: opaque, delta: { type: 'text', text: 'second' } },
      { event_type: 'interaction.completed', interaction: {
        status: 'completed', usage: { total_input_tokens: 1, total_output_tokens: 2, total_tokens: 3 },
      } },
    ])
    expect(chunks).toEqual([
      { type: 'block-start', index: 0, blockType: 'text' },
      { type: 'text-delta', index: 0, text: 'first' },
      { type: 'block-start', index: 1, blockType: 'reasoning' },
      { type: 'block-end', index: 0, block: { type: 'text', text: 'first' } },
      { type: 'block-start', index: 2, blockType: 'text' },
      { type: 'text-delta', index: 2, text: 'second' },
      { type: 'block-end', index: 1, block: { type: 'reasoning', kind: 'summary', text: '', providerState: {} } },
      { type: 'block-end', index: 2, block: { type: 'text', text: 'second' } },
      { type: 'usage', usage: { inputTokens: 1, outputTokens: 2, totalTokens: 3 } },
      { type: 'finish', reason: { kind: 'stop' } },
    ])
  })

  it('closes the source iterator when the consumer returns during an open step', async () => {
    let released = false
    async function* source(): AsyncIterable<ProtocolSseEvent> {
      try {
        yield { event: 'step.start', data: '{"index":0,"step":{"type":"model_output"}}' }
      } finally {
        released = true
      }
    }
    const stream = translateGeminiInteractionsStream(source(), 'Gemini test')
    await expect(stream.next()).resolves.toMatchObject({ value: { type: 'block-start' } })
    expect(released).toBe(false)
    await stream.return(undefined)
    expect(released).toBe(true)
  })

  it('reports a failed interaction before closing an open function call', async () => {
    const stream = translateGeminiInteractionsStream(events([
      { event_type: 'step.start', index: 0, step: { type: 'function_call', id: 'call' } },
      { event_type: 'interaction.completed', interaction: { status: 'failed' } },
    ]), 'Gemini test')
    await expect(stream.next()).resolves.toMatchObject({ value: { type: 'block-start', blockType: 'tool-call' } })
    await expect(stream.next()).rejects.toMatchObject({ code: 'SERVER', message: 'Gemini test interaction failed' })
  })

  it('fails closed for malformed and truncated streams', async () => {
    async function* malformed(): AsyncIterable<ProtocolSseEvent> {
      yield { event: 'step.delta', data: '{bad' }
    }
    await expect(async () => {
      for await (const _chunk of translateGeminiInteractionsStream(malformed(), 'Gemini test')) { /* drain */ }
    }).rejects.toMatchObject({ code: 'MALFORMED_RESPONSE' })

    await expect(async () => {
      for await (const _chunk of translateGeminiInteractionsStream(events([
        { event_type: 'step.start', index: 0, step: { type: 'model_output' } },
      ]), 'Gemini test')) { /* drain */ }
    }).rejects.toMatchObject({ code: 'STREAM_CLOSED' })
  })
})
