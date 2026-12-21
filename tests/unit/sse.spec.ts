import { describe, expect, it, vi } from 'vitest'
import { ModelAdapter, ModelError } from '@alvin0/ai-agent-sdk-core'
import { parseSse, type SseEvent } from '@alvin0/ai-agent-sdk-provider-http'
import { requireWireRuntime } from '../../packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts'
import { translateChatCompletionsStream } from '../../packages/protocol-openai-chat-completions/src/translate.ts'

function byteStream(chunks: readonly Uint8Array[]): ReadableStream<Uint8Array> {
  return new ReadableStream({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(chunk)
      controller.close()
    },
  })
}

async function collect(
  stream: ReadableStream<Uint8Array>,
  onActivity?: () => void,
  teardownTimeoutMs?: number,
) {
  const events = []
  for await (const event of parseSse(stream, onActivity, teardownTimeoutMs)) events.push(event)
  return events
}

describe('parseSse', () => {
  it('preserves the partial event when promoting long lines to a persistent decoder', async () => {
    const data = '🌍'.repeat(5000)
    const bytes = new TextEncoder().encode('event: large\ndata: ' + data + '\r\n\r\ndata: next\n\n')
    const chunks = []
    for (let offset = 0; offset < bytes.length; offset += 509) chunks.push(bytes.subarray(offset, offset + 509))
    await expect(collect(byteStream(chunks))).resolves.toEqual([{ event: 'large', data }, { data: 'next' }])
  })

  it('reassembles split UTF-8, CRLF framing, BOM, named events, and multiline data', async () => {
    const encoded = new TextEncoder().encode('\uFEFFevent: delta\r\ndata: xin\r\ndata: chào 👋\r\n\r\n')
    const chunks = [
      encoded.subarray(0, 7),
      encoded.subarray(7, encoded.length - 3),
      encoded.subarray(encoded.length - 3),
    ]
    await expect(collect(byteStream(chunks))).resolves.toEqual([
      { event: 'delta', data: 'xin\nchào 👋' },
    ])
  })

  it('uses WHATWG replacement semantics for malformed and split UTF-8', async () => {
    const prefix = new TextEncoder().encode('data: ')
    const suffix = new TextEncoder().encode('\n\n')
    const chunks = [
      new Uint8Array([...prefix, 0xf0, 0x9f]),
      new Uint8Array([0x41, 0x80, ...suffix]),
    ]
    await expect(collect(byteStream(chunks))).resolves.toEqual([
      { event: undefined, data: '\uFFFDA\uFFFD' },
    ])
  })

  it('accepts CR, LF, IDs, empty data and ignores retry as transport policy', async () => {
    const bytes = new TextEncoder().encode([
      'retry: 1\r',
      'id: opaque\r',
      'data:\r',
      '\r',
      'data: next\n',
      '\n',
    ].join(''))
    await expect(collect(byteStream([bytes]))).resolves.toEqual([
      { event: undefined, data: '' },
      { event: undefined, data: 'next' },
    ])
  })

  it('counts comments as activity without exposing them as protocol events', async () => {
    const activity = vi.fn()
    const bytes = new TextEncoder().encode(': keepalive\n\ndata: value\n\n')
    await expect(collect(byteStream([bytes]), activity)).resolves.toEqual([
      { event: undefined, data: 'value' },
    ])
    expect(activity).toHaveBeenCalledTimes(2)
  })

  it('drains a multi-batch read before asking the body for more bytes', async () => {
    const count = 271
    const activity = vi.fn()
    const bytes = new TextEncoder().encode(Array.from({ length: count }, (_, index) =>
      'event: delta\r\ndata: ' + index + '\r\n\r\n').join('') + ': keep-alive\r\n\r\n')
    let pulls = 0
    const stream = new ReadableStream<Uint8Array>({
      pull(controller) {
        if (++pulls === 1) controller.enqueue(bytes)
        else controller.close()
      },
    }, { highWaterMark: 0 })
    const parser = parseSse(stream, activity)
    for (let index = 0; index < count; index++) {
      expect(await parser.next()).toEqual({ done: false, value: { event: 'delta', data: String(index) } })
      expect(pulls).toBe(1)
      expect(activity).toHaveBeenCalledTimes(2)
    }
    expect((await parser.next()).done).toBe(true)
    expect(pulls).toBe(2)
    expect(stream.locked).toBe(false)
  })

  it('preserves event data at every split of a multi-byte frame', async () => {
    const bytes = new TextEncoder().encode('event: \uFEFF▶\r\ndata: 🧪\r\n\r\ndata:\n\n')
    const expected = [{ event: '\uFEFF▶', data: '🧪' }, { event: undefined, data: '' }]
    for (let split = 1; split < bytes.length; split++) {
      await expect(collect(byteStream([bytes.subarray(0, split), bytes.subarray(split)]))).resolves.toEqual(expected)
    }
  })

  it('accepts a shared backing buffer with a nonzero view offset', async () => {
    const payload = new TextEncoder().encode('data: shared\n\n')
    const view = new Uint8Array(new SharedArrayBuffer(payload.length + 4), 2, payload.length)
    view.set(payload)
    await expect(collect(byteStream([view]))).resolves.toEqual([{ event: undefined, data: 'shared' }])
  })

  it('crosses the decoder boundary once per chunk with no additional EOF call', async () => {
    const key = Symbol.for('@alvin0/ai-agent-sdk/provider-http-bridge')
    const bridge = Reflect.get(ModelAdapter, key) as {
      sseChunk(bytes: Uint8Array, state: string): Uint8Array
      SseDecoder: { prototype: { push(bytes: Uint8Array): Uint8Array; finish(): Uint8Array } }
    }
    const read = vi.spyOn(bridge, 'sseChunk')
    const push = vi.spyOn(bridge.SseDecoder.prototype, 'push')
    const finish = vi.spyOn(bridge.SseDecoder.prototype, 'finish')
    try {
      const frame = new TextEncoder().encode('data: value\n\n'.repeat(256))
      expect(await collect(byteStream([frame, frame]))).toHaveLength(512)
      expect(read).toHaveBeenCalledTimes(2)
      expect(push).not.toHaveBeenCalled()
      expect(finish).not.toHaveBeenCalled()
    } finally {
      read.mockRestore()
      push.mockRestore()
      finish.mockRestore()
    }
  })

  it('preserves pending frames when switching a partially consumed stream to translation', async () => {
    const frame = JSON.stringify({ choices: [{ index: 0, delta: { content: 'remaining 🧪' }, finish_reason: 'stop' }] })
    const bytes = new TextEncoder().encode(`data: first\n\ndata: ${frame}\n\n`)
    const stream = parseSse(byteStream([bytes]))
    expect(await stream.next()).toMatchObject({ done: false, value: { data: 'first' } })
    const actual = []
    for await (const chunk of translateChatCompletionsStream(stream, 'Fixture')) actual.push(chunk)
    async function* remaining() { yield { event: undefined, data: frame } }
    const expected = []
    for await (const chunk of translateChatCompletionsStream(remaining(), 'Fixture')) expected.push(chunk)
    expect(expected.length).toBeGreaterThan(0)
    expect(actual).toEqual(expected)
  })

  it('translates a whole decoder batch with one call and preserves chunks before a syntax fault', async () => {
    const frames = Array.from({ length: 128 }, (_, index) => JSON.stringify({
      choices: [{ index: 0, delta: { content: `text ${index} 🧪 ` } }],
    })).concat('not json')
    const input = new TextEncoder().encode(frames.map(data => `data: ${data}\n\n`).join(''))
    const { prototype } = requireWireRuntime().ChatTranslator
    const bytes = vi.spyOn(prototype, 'pushBytes')
    const packet = vi.spyOn(prototype, 'pushPacket')
    const single = vi.spyOn(prototype, 'push')
    async function* unbatched() {
      for (const data of frames) yield { event: undefined, data }
    }
    async function consume(events: AsyncIterable<SseEvent>) {
      const chunks = []
      let error
      try {
        for await (const chunk of translateChatCompletionsStream(events, 'Fixture')) chunks.push(chunk)
      } catch (failure) { error = failure }
      return { chunks, error }
    }
    try {
      const actual = await consume(parseSse(byteStream([input])))
      expect(bytes).toHaveBeenCalledTimes(1)
      expect(bytes.mock.calls[0]?.[0]).toBe(input)
      expect(packet).not.toHaveBeenCalled()
      expect(single).not.toHaveBeenCalled()
      // A decoder that only offers event packets retains the old one-call path.
      const source = parseSse(byteStream([input]))
      const symbol = Symbol.for('@alvin0/ai-agent-sdk.provider-sse-data-packets.v1')
      const legacy = { [Symbol.asyncIterator]: () => source }
      Object.defineProperty(legacy, symbol, { value: Reflect.get(source, symbol) })
      const translated = await consume(legacy)
      expect(packet).toHaveBeenCalledTimes(1)
      expect(bytes).toHaveBeenCalledTimes(1)
      expect(single).not.toHaveBeenCalled()
      expect(translated).toEqual(actual)
      const expected = await consume(unbatched())
      expect(single).toHaveBeenCalledTimes(frames.length)
      expect(actual.chunks).toEqual(expected.chunks)
      expect(actual.error).toMatchObject({ code: 'MALFORMED_RESPONSE', cause: expect.any(SyntaxError) })
      expect(actual.error).toEqual(expected.error)
    } finally {
      bytes.mockRestore()
      packet.mockRestore()
      single.mockRestore()
    }
  })

  it('does not dispatch an unterminated event tail at EOF', async () => {
    const bytes = new TextEncoder().encode('data: truncated')
    await expect(collect(byteStream([bytes]))).resolves.toEqual([])
  })

  it('releases the body reader when the consumer stops after one event', async () => {
    const cancel = vi.fn()
    const stream = new ReadableStream<Uint8Array>({
      start(controller) { controller.enqueue(new TextEncoder().encode('data: value\n\n')) },
      cancel,
    })
    for await (const event of parseSse(stream)) {
      expect(event.data).toBe('value')
      break
    }
    expect(cancel).toHaveBeenCalledTimes(1)
    expect(stream.locked).toBe(false)
  })

  it('rejects an event that exceeds the bounded parser buffer', async () => {
    const bytes = new TextEncoder().encode(`data: ${'x'.repeat(1_048_577)}`)
    await expect(collect(byteStream([bytes]))).rejects.toThrow(/buffer/i)
  })

  it('preserves a primary parser-path failure when body cancellation also fails', async () => {
    const bytes = new TextEncoder().encode('data: value\n\n')
    const stream = new ReadableStream<Uint8Array>({
      start(controller) { controller.enqueue(bytes) },
      cancel() { return Promise.reject(new Error('secondary cancellation failure')) },
    })
    await expect(collect(stream, () => {
      throw new ModelError('primary parser failure', 'PRIMARY_PARSER_FAILURE')
    }, 10)).rejects.toMatchObject({ code: 'PRIMARY_PARSER_FAILURE' })
    expect(stream.locked).toBe(false)
  })

  it('bounds a hanging body cancellation without replacing the primary failure', async () => {
    const bytes = new TextEncoder().encode('data: value\n\n')
    const stream = new ReadableStream<Uint8Array>({
      start(controller) { controller.enqueue(bytes) },
      cancel() { return new Promise<void>(() => {}) },
    })
    const startedAt = Date.now()
    await expect(collect(stream, () => {
      throw new ModelError('primary parser failure', 'PRIMARY_PARSER_FAILURE')
    }, 10)).rejects.toMatchObject({ code: 'PRIMARY_PARSER_FAILURE' })
    expect(Date.now() - startedAt).toBeLessThan(250)
    expect(stream.locked).toBe(false)
  })
})
