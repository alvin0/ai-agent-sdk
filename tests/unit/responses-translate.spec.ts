import { describe, expect, it } from 'vitest'
import {
  translateResponsesStream,
  type ProtocolSseEvent,
} from '@alvin0/ai-agent-sdk-protocol-responses'
import { createTextMessage, validateUsageCounters } from '@alvin0/ai-agent-sdk-core'
import { providerRequest } from './fixtures.ts'

async function* events(values: readonly object[]): AsyncIterable<ProtocolSseEvent> {
  for (const value of values) yield { event: undefined, data: JSON.stringify(value) }
}

describe('Responses assistant message phase', () => {
  it('maps commentary phase onto streaming deltas and the authoritative text block', async () => {
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', item: { id: 'm1', type: 'message', phase: 'commentary' } },
      { type: 'response.output_text.delta', item_id: 'm1', delta: 'Checking now.' },
      { type: 'response.output_item.done', item: {
        id: 'm1', type: 'message', phase: 'commentary',
        content: [{ type: 'output_text', text: 'Checking now.' }],
      } },
      { type: 'response.completed', response: {} },
    ]), 'test')) chunks.push(chunk)
    expect(chunks).toContainEqual({ type: 'text-delta', index: 0, text: 'Checking now.', phase: 'commentary' })
    expect(chunks).toContainEqual({
      type: 'block-end', index: 0,
      block: { type: 'text', text: 'Checking now.', phase: 'commentary' },
    })
  })

  it('labels reasoning summary and reasoning content deltas by their source', async () => {
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', item: { id: 'rs_1', type: 'reasoning' } },
      { type: 'response.reasoning_summary_text.delta', item_id: 'rs_1', summary_index: 0, delta: 'Plan.' },
      { type: 'response.output_item.done', item: {
        id: 'rs_1', type: 'reasoning', summary: [{ type: 'summary_text', text: 'Plan.' }],
      } },
      { type: 'response.output_item.added', item: { id: 'rs_2', type: 'reasoning' } },
      { type: 'response.reasoning_text.delta', item_id: 'rs_2', delta: 'raw step' },
      { type: 'response.output_item.done', item: { id: 'rs_2', type: 'reasoning', summary: [] } },
      { type: 'response.completed', response: {} },
    ]), 'test')) chunks.push(chunk)
    expect(chunks).toContainEqual({ type: 'reasoning-delta', index: 0, text: 'Plan.', kind: 'summary' })
    expect(chunks).toContainEqual({ type: 'reasoning-delta', index: 1, text: 'raw step', kind: 'content' })
    expect(chunks).toContainEqual(expect.objectContaining({
      type: 'block-end', index: 0,
      block: expect.objectContaining({ type: 'reasoning', text: 'Plan.', kind: 'summary' }),
    }))
    expect(chunks).toContainEqual(expect.objectContaining({
      type: 'block-end', index: 1,
      block: expect.objectContaining({ type: 'reasoning', text: 'raw step', kind: 'content' }),
    }))
  })

  it('leaves a reasoning item unlabelled when it streamed both summary and content', async () => {
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', item: { id: 'rs_1', type: 'reasoning' } },
      { type: 'response.reasoning_summary_text.delta', item_id: 'rs_1', summary_index: 0, delta: 'Plan.' },
      { type: 'response.reasoning_text.delta', item_id: 'rs_1', delta: 'raw' },
      { type: 'response.output_item.done', item: { id: 'rs_1', type: 'reasoning', summary: [] } },
      { type: 'response.completed', response: {} },
    ]), 'test')) chunks.push(chunk)
    const block = chunks.find(chunk => chunk.type === 'block-end')
    expect(block?.type === 'block-end' && block.block).toMatchObject({ type: 'reasoning' })
    expect(block?.type === 'block-end' && 'kind' in block.block).toBe(false)
    // Each delta still says where it came from.
    expect(chunks.filter(chunk => chunk.type === 'reasoning-delta')
      .map(chunk => chunk.type === 'reasoning-delta' && chunk.kind))
      .toEqual(['summary', 'content'])
  })

  it('preserves strict part identity, omitted indexes, and UTF-16 in mixed reasoning', async () => {
    const id = 'reasoning\ud800'
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', output_index: 60, item: { id, type: 'reasoning' } },
      { type: 'response.output_item.added', item: { id, type: 'reasoning' } },
      { type: 'response.reasoning_summary_text.delta', item_id: id, summary_index: '0', delta: 'a' },
      { type: 'response.reasoning_summary_text.delta', item_id: id, summary_index: 0, delta: 'b' },
      { type: 'response.reasoning_summary_text.delta', item_id: id, delta: 'c' },
      { type: 'response.reasoning_summary_text.delta', item_id: id, summary_index: null, delta: 'd' },
      { type: 'response.reasoning_text.delta', item_id: id, content_index: 0, delta: '\ud83d' },
      { type: 'response.reasoning_text.delta', item_id: id, delta: '\udc36' },
      { type: 'response.reasoning_text.delta', item_id: id, content_index: 1, delta: '\ud800' },
      { type: 'response.output_item.done', item: { id, type: 'reasoning' } },
      { type: 'response.completed' },
    ]), 'test')) chunks.push(chunk)
    expect(chunks.filter(chunk => chunk.type === 'block-start')).toEqual([
      { type: 'block-start', index: 0, blockType: 'reasoning' },
    ])
    expect(chunks.filter(chunk => chunk.type === 'reasoning-delta').map(chunk => chunk.text))
      .toEqual(['a', '\n\nb', 'c', 'd', '\ud83d', '\udc36', '\n\n\ud800'])
    expect(chunks.at(-2)).toEqual({
      type: 'block-end', index: 0, block: { type: 'reasoning', text: 'a\n\nbcd🐶\n\n\ud800', providerState: { id } },
    })
  })

  it('labels a reasoning item from its done summary even when nothing streamed', async () => {
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', item: { id: 'rs_1', type: 'reasoning' } },
      { type: 'response.output_item.done', item: {
        id: 'rs_1', type: 'reasoning',
        summary: [{ type: 'summary_text', text: 'A' }, { type: 'summary_text', text: 'B' }],
      } },
      { type: 'response.output_item.added', item: { id: 'rs_2', type: 'reasoning' } },
      { type: 'response.output_item.done', item: {
        id: 'rs_2', type: 'reasoning', summary: [], encrypted_content: 'x',
      } },
      { type: 'response.completed', response: {} },
    ]), 'test')) chunks.push(chunk)
    const blocks = chunks.flatMap(chunk => chunk.type === 'block-end' ? [chunk.block] : [])
    expect(blocks[0]).toMatchObject({ type: 'reasoning', text: 'A\n\nB', kind: 'summary' })
    expect('kind' in blocks[1]!).toBe(false)
  })

  it('keeps native web-search nodes and URL citations', async () => {
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', item: { id: 'ws_1', type: 'web_search_call' } },
      { type: 'response.output_item.done', item: {
        id: 'ws_1', type: 'web_search_call', status: 'completed',
        action: { type: 'search', query: 'SDK' },
      } },
      { type: 'response.output_item.added', item: { id: 'm1', type: 'message' } },
      { type: 'response.output_text.delta', item_id: 'm1', delta: 'Found it.' },
      { type: 'response.output_item.done', item: {
        id: 'm1', type: 'message', content: [{
          type: 'output_text', text: 'Found it.', annotations: [{
            type: 'url_citation', url: 'https://example.com/sdk', title: 'SDK',
            start_index: 0, end_index: 8,
          }],
        }],
      } },
      { type: 'response.completed', response: {} },
    ]), 'test')) chunks.push(chunk)
    expect(chunks).toContainEqual({
      type: 'block-end', index: 0,
      block: {
        type: 'native-tool-call', id: 'ws_1', name: 'web-search', status: 'completed',
        arguments: { type: 'search', query: 'SDK' }, content: [],
        providerState: {
          id: 'ws_1', type: 'web_search_call', status: 'completed',
          action: { type: 'search', query: 'SDK' },
        },
      },
    })
    expect(chunks).toContainEqual({
      type: 'block-end', index: 1,
      block: {
        type: 'text', text: 'Found it.', annotations: [{
          type: 'url-citation', url: 'https://example.com/sdk', title: 'SDK',
          startIndex: 0, endIndex: 8,
        }],
      },
    })
    expect(chunks.at(-1)).toEqual({ type: 'finish', reason: { kind: 'stop' } })
  })

  it('streams partial images and closes with the requested output media type', async () => {
    const chunks = []
    const request = providerRequest({
      messages: [createTextMessage('draw it')],
      tools: [{ type: 'native', name: 'image-generation', format: 'jpeg' }],
    })
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.output_item.added', item: { id: 'ig_1', type: 'image_generation_call' } },
      {
        type: 'response.image_generation_call.partial_image', item_id: 'ig_1',
        partial_image_b64: 'PART', partial_image_index: 0,
      },
      { type: 'response.output_item.done', item: {
        id: 'ig_1', type: 'image_generation_call', status: 'completed', result: 'FINAL',
      } },
      { type: 'response.completed', response: {} },
    ]), 'test', request)) chunks.push(chunk)
    expect(chunks).toContainEqual({
      type: 'image-delta', index: 0, itemId: 'ig_1', data: 'PART',
      mediaType: 'image/jpeg', partialIndex: 0,
    })
    expect(chunks).toContainEqual({
      type: 'block-end', index: 0,
      block: {
        type: 'native-tool-call', id: 'ig_1', name: 'image-generation', status: 'completed',
        content: [{
          type: 'image', source: { kind: 'base64', mediaType: 'image/jpeg', data: 'FINAL' },
        }],
        // The image is kept once, in content.
        providerState: { id: 'ig_1', type: 'image_generation_call', status: 'completed' },
      },
    })
  })
})

describe('Responses usage normalization', () => {
  async function translatedUsage(usage: object) {
    const chunks = []
    for await (const chunk of translateResponsesStream(events([
      { type: 'response.completed', response: { usage } },
    ]), 'test')) chunks.push(chunk)
    return chunks.find(chunk => chunk.type === 'usage')?.usage
  }

  it('treats omitted cache details as authoritative zero', async () => {
    const usage = await translatedUsage({ input_tokens: 10, output_tokens: 2, total_tokens: 12 })
    expect(usage).toEqual({ inputTokens: 10, outputTokens: 2, totalTokens: 12 })
    expect(validateUsageCounters(usage, true)).toMatchObject({
      complete: true,
      invalidFields: [],
      reported: { inputTokens: 10, outputTokens: 2, totalTokens: 12 },
    })
  })

  it('subtracts the cached subset while keeping all input buckets disjoint', async () => {
    const usage = await translatedUsage({
      input_tokens: 10,
      input_tokens_details: { cached_tokens: 4 },
      output_tokens: 2,
      total_tokens: 12,
    })
    expect(usage).toEqual({
      inputTokens: 6,
      outputTokens: 2,
      totalTokens: 12,
      cacheReadTokens: 4,
    })
    expect(validateUsageCounters(usage, true).complete).toBe(true)
  })

  it('keeps a partial provider report partial instead of inventing zero output', async () => {
    const usage = await translatedUsage({ input_tokens: 10 })
    expect(usage).toEqual({ inputTokens: 10 })
    expect(validateUsageCounters(usage, true).complete).toBe(false)
  })

  it.each([
    { name: 'live cache write', input: 4773, read: 0, write: 4770, output: 2012 },
    { name: 'mixed cache read/write', input: 5000, read: 1000, write: 2000, output: 12 },
    { name: 'fully cached input', input: 5000, read: 1000, write: 4000, output: 12 },
  ])('keeps $name disjoint without changing provider totals', async ({ input, read, write, output }) => {
    const usage = await translatedUsage({ input_tokens: input,
      input_tokens_details: { cached_tokens: read, cache_write_tokens: write },
      output_tokens: output, total_tokens: input + output })
    expect(usage).toEqual({ inputTokens: input - read - write, outputTokens: output,
      totalTokens: input + output, ...read === 0 ? {} : { cacheReadTokens: read }, cacheWriteTokens: write })
    expect(validateUsageCounters(usage, true)).toMatchObject({ complete: true, invalidFields: [] })
  })

  it('subtracts cache writes when the cache-read detail is absent', async () => {
    const usage = await translatedUsage({ input_tokens: 10,
      input_tokens_details: { cache_write_tokens: 6 }, output_tokens: 2 })
    expect(usage).toEqual({ inputTokens: 4, cacheWriteTokens: 6, outputTokens: 2 })
    expect(validateUsageCounters(usage, true)).toMatchObject({ complete: true, reported: { totalTokens: 12 } })
  })

  it.each([
    { cached_tokens: 4, cache_write_tokens: 8 },
    { cached_tokens: 0, cache_write_tokens: -1 },
    { cached_tokens: 0, cache_write_tokens: 0.5 },
    { cached_tokens: 0, cache_write_tokens: 'invalid' },
    { cached_tokens: 0, cache_write_tokens: null },
  ])('leaves invalid cache-write counters rejectable: %j', async (details) => {
    const usage = await translatedUsage({ input_tokens: 10, input_tokens_details: details,
      output_tokens: 2, total_tokens: 12 })
    expect(usage?.cacheWriteTokens).toBe(details.cache_write_tokens)
    expect(validateUsageCounters(usage, true).complete).toBe(false)
  })

  it.each(['response.incomplete', 'response.failed'])('normalizes cache writes on %s before stopping', async (type) => {
    const stream = translateResponsesStream(events([{ type, response: {
      incomplete_details: { reason: 'max_output_tokens' }, error: { code: 'server_error', message: 'Failed' },
      usage: { input_tokens: 10, input_tokens_details: { cache_write_tokens: 6 },
        output_tokens: 2, total_tokens: 12 },
    } }]), 'test')[Symbol.asyncIterator]()
    const first = await stream.next()
    expect(first).toMatchObject({ value: { type: 'usage',
      usage: { inputTokens: 4, cacheWriteTokens: 6, outputTokens: 2, totalTokens: 12 } } })
    await stream.return(undefined)
  })

  it('retains malformed counters for the accounting boundary to reject', async () => {
    const usage = await translatedUsage({
      input_tokens: 10,
      input_tokens_details: { cached_tokens: 'not-a-counter' },
      output_tokens: 2,
    })
    expect(usage).toEqual({
      inputTokens: 10,
      outputTokens: 2,
      cacheReadTokens: 'not-a-counter',
    })
    expect(validateUsageCounters(usage, true)).toMatchObject({
      complete: false,
      invalidFields: ['cacheReadTokens'],
      reported: { inputTokens: 10, outputTokens: 2 },
    })
  })
})

describe('Responses failed response', () => {
  it('reports usage on a failed response before propagating the error', async () => {
    const stream = translateResponsesStream(events([{ type: 'response.failed', response: {
      status: 'failed', error: { code: 'server_error', message: 'Transient failure' },
      usage: { input_tokens: 8, output_tokens: 2, total_tokens: 10 },
    } }]), 'test')[Symbol.asyncIterator]()
    expect(await stream.next()).toMatchObject({ done: false, value: {
      type: 'usage', usage: { inputTokens: 8, outputTokens: 2, totalTokens: 10 },
    } })
    await expect(stream.next()).rejects.toMatchObject({ code: 'SERVER', message: 'Transient failure' })
  })
  async function failure(response: object) {
    try {
      for await (const _chunk of translateResponsesStream(events([
        { type: 'response.created', response: { id: 'resp_1', status: 'in_progress' } },
        { type: 'response.failed', response },
      ]), 'Codex')) { /* drain */ }
    } catch (error) {
      return error as { code: string; message: string }
    }
    throw new Error('expected the stream to fail')
  }

  it('names the response id and status when the provider sends no error body', async () => {
    const error = await failure({ id: 'resp_1', status: 'failed', error: null })
    expect(error.code).toBe('SERVER')
    expect(error.message).toBe('Codex reported a failed response (no error detail, response resp_1, status failed)')
  })

  it('keeps the provider message when there is one and classifies its code', async () => {
    const error = await failure({ id: 'resp_1', status: 'failed',
      error: { code: 'rate_limit_exceeded', message: 'Slow down' } })
    expect(error).toMatchObject({ code: 'RATE_LIMIT', message: 'Slow down' })
  })

  it('drops an id that is not a plain identifier', async () => {
    const error = await failure({ id: 'resp 1\nforged', status: 'failed' })
    expect(error.message).toBe('Codex reported a failed response (no error detail, status failed)')
  })
})
