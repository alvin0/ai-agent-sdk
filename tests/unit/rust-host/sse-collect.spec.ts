import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import {
  asyncIterateRustTask, createRustHost, runRustTask,
} from '../../../packages/core/src/internal/rust-host/index.ts'
import { getRustRuntime, rustRuntimeBackend } from '../../../packages/core/src/internal/rust-runtime/index.ts'
import type { RustTask } from '../../../packages/core/src/internal/rust-runtime/index.ts'

interface Fixture {
  name: string
  status: number
  mediaType: string
  chunks: string[]
  limits: Record<string, number>
  events: unknown[]
  error: { code: string; message: string; status: number | null } | null
  abortAfterFirst?: string
}

const fixtureUrl = new URL('../../fixtures/parity/sse/collect.json', import.meta.url)
const fixtures = JSON.parse(readFileSync(fixtureUrl, 'utf8')) as Fixture[]
const origin = 'https://fixture.test'
const request = JSON.stringify({ url: origin + '/events', method: 'GET' })
const binding = getRustRuntime()
if (process.env.SDK_TEST_RUST_BACKEND && !binding) throw new Error('Missing forced Rust binding')

function responseFor(fixture: Fixture, holdOpen = fixture.abortAfterFirst !== undefined) {
  let pulls = 0
  let markPending!: () => void
  const pending = new Promise<void>(resolve => { markPending = resolve })
  const cancel = vi.fn()
  const fetch = vi.fn<typeof globalThis.fetch>(async () => new Response(new ReadableStream<Uint8Array>({
    pull(controller) {
      const chunk = fixture.chunks[pulls++]
      if (chunk !== undefined) {
        const bytes = Buffer.from(chunk, 'hex')
        const storage = new Uint8Array(bytes.length + 2)
        storage.set(bytes, 1)
        controller.enqueue(storage.subarray(1, -1))
      } else if (holdOpen) markPending()
      else controller.close()
    },
    cancel,
  }, { highWaterMark: 0 }), {
    status: fixture.status,
    headers: { 'content-type': fixture.mediaType },
  }))
  return { fetch, cancel, pending, pulls: () => pulls }
}

function watchFree(task: RustTask) {
  const free = vi.fn(() => task.free())
  return {
    poll: () => task.poll(),
    requestBody: (id: number) => task.requestBody(id),
    completeJson: (id: number, json: string) => task.completeJson(id, json),
    completeBytes: (id: number, bytes: Uint8Array | null) => task.completeBytes(id, bytes),
    fail: (id: number, json: string) => task.fail(id, json),
    abort: (json: string) => task.abort(json),
    free,
  }
}

// The forced-runtime harness installs the binding before importing this suite.
if (binding) describe(`sseCollect (${rustRuntimeBackend()})`, () => {
  it.each(fixtures)('$name', async fixture => {
    const response = responseFor(fixture)
    const host = createRustHost({ fetch: response.fetch })
    const task = watchFree(binding.sseCollect(request, JSON.stringify(fixture.limits), host.sync))
    const controller = new AbortController()
    const events: unknown[] = []
    const expectedError = fixture.error && {
      ...fixture.error, message: fixture.error.message.replace('{{origin}}', origin),
    }

    if (fixture.abortAfterFirst !== undefined) {
      const iterator = asyncIterateRustTask(task, host, { signal: controller.signal })
      events.push((await iterator.next()).value)
      const next = iterator.next()
      const assertion = expect(next).rejects.toBe(fixture.abortAfterFirst)
      await response.pending
      controller.abort(fixture.abortAfterFirst)
      await assertion
      expect(response.cancel).toHaveBeenCalledExactlyOnceWith(fixture.abortAfterFirst)
    } else {
      const run = runRustTask(task, host, { onEmit: event => events.push(event) })
      if (expectedError) await expect(run).rejects.toEqual(expectedError)
      else await expect(run).resolves.toBeNull()
    }
    expect(events).toEqual(fixture.events)
    expect(response.fetch).toHaveBeenCalledExactlyOnceWith(
      origin + '/events', expect.objectContaining({ redirect: 'manual' }),
    )
    expect(task.free).toHaveBeenCalledTimes(1)
  })

  it('waits for a consumer pull before reading another chunk, then closes on return', async () => {
    const fixture = {
      name: 'iterator return', status: 200, mediaType: 'text/event-stream',
      chunks: ['646174613a2066697273740a0a', '646174613a207365636f6e640a0a'],
      limits: {}, events: [], error: null,
    }
    const response = responseFor(fixture, true)
    const host = createRustHost({ fetch: response.fetch })
    // The binding also supports the two-argument factory with its platform clock.
    const task = watchFree(binding.sseCollect(request, '{}'))
    const iterator = asyncIterateRustTask(task, host)
    expect(await iterator.next()).toEqual({ done: false, value: { event: null, data: 'first' } })
    expect(response.pulls()).toBe(1)
    expect(await iterator.next()).toEqual({ done: false, value: { event: null, data: 'second' } })
    expect(response.pulls()).toBe(2)
    await expect(iterator.return?.('stop')).resolves.toEqual({ done: true, value: 'stop' })
    expect(response.cancel).toHaveBeenCalledTimes(1)
    expect(task.free).toHaveBeenCalledTimes(1)
    expect(await iterator.next()).toEqual({ done: true, value: undefined })
  })

  it('interrupts a pending next() on throw and frees the task', async () => {
    const response = responseFor({
      name: 'iterator throw', status: 200, mediaType: 'text/event-stream',
      chunks: [], limits: {}, events: [], error: null,
    }, true)
    const host = createRustHost({ fetch: response.fetch })
    const task = watchFree(binding.sseCollect(request, '{}', host.sync))
    const iterator = asyncIterateRustTask(task, host)
    const next = iterator.next()
    await response.pending
    const error = new Error('consumer failure')
    await expect(iterator.throw?.(error)).rejects.toBe(error)
    await expect(next).resolves.toEqual({ done: true, value: undefined })
    expect(response.cancel).toHaveBeenCalledTimes(1)
    expect(task.free).toHaveBeenCalledTimes(1)
  })

  it.each([
    ['https://FIXTURE.test:443', 'https://fixture.test/'],
    ['https://fixture.test/a b', 'https://fixture.test/a%20b'],
  ])('accepts a response URL normalized from %s', async (url, normalized) => {
    const response = new Response('data: ok\n\n', { headers: { 'content-type': 'text/event-stream' } })
    Object.defineProperty(response, 'url', { value: normalized })
    const host = createRustHost({ fetch: vi.fn<typeof globalThis.fetch>().mockResolvedValue(response) })
    const task = binding.sseCollect(JSON.stringify({ url, method: 'GET' }), '{}', host.sync)
    const onEmit = vi.fn()
    await expect(runRustTask(task, host, { onEmit })).resolves.toBeNull()
    expect(onEmit).toHaveBeenCalledWith({ event: null, data: 'ok' }, expect.any(AbortSignal))
  })

  it.each([0, 2 * 1024 * 1024])('transfers a %i byte request body through typed arrays', async size => {
    const backing = new Uint8Array(size + 2).fill(38)
    const body = backing.subarray(1, -1)
    if (size > 0) body.set([0, 255])
    const fetch = vi.fn<typeof globalThis.fetch>(async (_url, init) => {
      expect(init?.body).toBeInstanceOf(Uint8Array)
      const bytes = init?.body as Uint8Array
      expect(bytes.length).toBe(size)
      expect(bytes.every((byte, index) => byte === body[index])).toBe(true)
      return new Response('', { headers: { 'content-type': 'text/event-stream' } })
    })
    const host = createRustHost({ fetch })
    const task = binding.sseCollect(JSON.stringify({ url: origin, method: 'POST' }), '{}', host.sync, body)
    const requestBody = vi.fn((id: number) => task.requestBody(id))
    const wrapped = {
      ...watchFree(task),
      poll() {
        const json = task.poll()
        if (requestBody.mock.calls.length === 0) {
          expect(JSON.parse(json)).toEqual({
            done: null,
            ops: [{ id: 0, kind: 'fetch', payload: { method: 'POST', url: origin, headers: [], hasBody: true } }],
          })
        }
        return json
      },
      requestBody,
    }
    expect(task.requestBody(123)).toBeNull()
    await expect(runRustTask(wrapped, host)).resolves.toBeNull()
    expect(requestBody).toHaveBeenCalledExactlyOnceWith(0)
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  class ToolError extends Error {
    override name = 'ToolError'
    readonly code = 'TOOL_FAILED'
  }

  it.each([
    { label: 'custom Error', error: new ToolError('tool failed') },
    { label: 'plain object', error: { message: 'tool failed', details: { retry: false } } },
    { label: 'undefined', error: undefined },
  ])('rethrows a tool callback rejection by identity ($label)', async ({ error }) => {
    const tool = vi.fn(async () => { throw error })
    const host = createRustHost({ callbacks: new Map([['tool', tool]]) })
    const task = watchFree(binding.callHost('tool', '{"input":42}'))
    const fail = vi.fn(task.fail)
    const run = runRustTask({ ...task, fail }, host)
    await expect(run).rejects.toBe(error)
    expect(tool).toHaveBeenCalledExactlyOnceWith({ input: 42 }, expect.any(AbortSignal))
    if (error instanceof ToolError) {
      expect(fail).toHaveBeenCalledExactlyOnceWith(0, expect.any(String))
      expect(JSON.parse(fail.mock.calls[0]![1])).toEqual({
        handle: expect.any(Number), name: 'ToolError', message: 'tool failed', code: 'TOOL_FAILED',
      })
    }
    expect(task.free).toHaveBeenCalledTimes(1)
  })

  it('rethrows a fetch rejection by identity through the SSE cause', async () => {
    const error = new TypeError('socket closed')
    const host = createRustHost({ fetch: vi.fn<typeof globalThis.fetch>().mockRejectedValue(error) })
    await expect(runRustTask(binding.sseCollect(request, '{}', host.sync), host)).rejects.toBe(error)
  })

  it('rethrows an emit rejection by identity through the SSE cause', async () => {
    const error = { type: 'consumer rejected event' }
    const host = createRustHost({
      fetch: vi.fn<typeof globalThis.fetch>(async () =>
        new Response('data: ok\n\n', { headers: { 'content-type': 'text/event-stream' } }),
      ),
    })
    const task = binding.sseCollect(request, '{}', host.sync)
    await expect(runRustTask(task, host, { onEmit: () => { throw error } })).rejects.toBe(error)
  })

  it('restores an abort reason by identity for the task and its pending fetch', async () => {
    const reason = { source: 'caller', context: { attempt: 1 } }
    const controller = new AbortController()
    const onAbort = vi.fn()
    const fetch = vi.fn<typeof globalThis.fetch>((_url, init) => new Promise((_resolve, reject) => {
      init?.signal?.addEventListener('abort', () => {
        onAbort(init.signal?.reason)
        reject(init.signal?.reason)
      }, { once: true })
    }))
    const host = createRustHost({ fetch })
    const run = runRustTask(binding.sseCollect(request, '{}', host.sync), host, { signal: controller.signal })
    const assertion = expect(run).rejects.toBe(reason)
    controller.abort(reason)
    await assertion
    expect(onAbort).toHaveBeenCalledExactlyOnceWith(reason)
  })

  it('rejects a response URL that differs after normalization', async () => {
    const response = new Response('')
    Object.defineProperty(response, 'url', { value: origin + '/different' })
    const fetch = vi.fn<typeof globalThis.fetch>().mockResolvedValue(response)
    const host = createRustHost({ fetch })
    await expect(runRustTask(binding.sseCollect(request, '{}', host.sync), host)).rejects.toMatchObject({
      code: 'HTTP_REDIRECT_REJECTED',
      status: 200,
    })
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('refuses an opaque redirect without a second request', async () => {
    const response = Response.error()
    Object.defineProperty(response, 'type', { value: 'opaqueredirect' })
    const fetch = vi.fn<typeof globalThis.fetch>().mockResolvedValue(response)
    const host = createRustHost({ fetch })
    await expect(runRustTask(binding.sseCollect(request, '{}', host.sync), host)).rejects.toEqual({
      code: 'HTTP_REDIRECT_REJECTED',
      message: 'provider transport rejected a redirect before following it',
      status: null,
    })
    expect(fetch).toHaveBeenCalledTimes(1)
  })

  it('drops a pending read when the idle timer wins', async () => {
    const response = responseFor({
      name: 'idle read', status: 200, mediaType: 'text/event-stream',
      chunks: [], limits: {}, events: [], error: null,
    }, true)
    const host = createRustHost({ fetch: response.fetch })
    const run = runRustTask(binding.sseCollect(request, '{"idleTimeoutMs":25}', host.sync), host)
    const assertion = expect(run).rejects.toEqual({
      code: 'TIMEOUT', message: 'provider stream idle for more than 25ms', status: null,
    })
    await response.pending
    await assertion
    expect(response.cancel).toHaveBeenCalledTimes(1)
  })
})

describe('generic Rust host execution', () => {
  it('returns random bytes as a typed array across Web Crypto quota boundaries', () => {
    const host = createRustHost()
    const random = vi.spyOn(crypto, 'getRandomValues')
    try {
      expect(host.sync('random', '65537')).toBeInstanceOf(Uint8Array)
      expect(random.mock.calls.map(([bytes]) => bytes?.byteLength)).toEqual([65_536, 1])
    } finally {
      random.mockRestore()
    }
  })

  it('leaves a failure referencing another task’s handle intact', async () => {
    let foreign: unknown
    const emit = { ops: [{ id: 0, kind: 'emit', payload: null }], done: null }
    const task: RustTask = {
      poll: vi.fn()
        .mockReturnValueOnce(JSON.stringify(emit))
        .mockImplementationOnce(() => JSON.stringify({ ops: [], done: { Err: foreign } })),
      requestBody: vi.fn(() => null),
      completeJson: vi.fn(),
      completeBytes: vi.fn(),
      fail: vi.fn((_id, json) => { foreign = JSON.parse(json) }),
      abort: vi.fn(),
      free: vi.fn(),
    }
    const error = new Error('first task')
    const host = createRustHost()
    await expect(runRustTask(task, host, { onEmit: () => { throw error } })).rejects.toBe(error)
    const terminal = { cause: foreign }
    const other: RustTask = {
      ...task,
      poll: vi.fn()
        .mockReturnValueOnce(JSON.stringify(emit))
        .mockReturnValueOnce(JSON.stringify({ ops: [], done: { Err: terminal } })),
      fail: vi.fn(),
    }
    await expect(runRustTask(other, host, {
      onEmit: () => { throw new Error('second task') },
    })).rejects.toEqual(terminal)
    expect(other.fail).toHaveBeenCalledTimes(1)
  })

  it('runs a registered async callback and acknowledges an async consumer', async () => {
    let step = 0
    const emit = vi.fn(async (value: unknown) => { expect(value).toBe('ready') })
    const task: RustTask = {
      poll() {
        return JSON.stringify([
          { ops: [{ id: 0, kind: 'call', payload: { callback: 'echo', value: 6 } }], done: null },
          { ops: [{ id: 1, kind: 'emit', payload: 'ready' }], done: null },
          { ops: [], done: { Ok: 'done' } },
        ][step++])
      },
      requestBody: vi.fn(() => null),
      completeJson: vi.fn(),
      completeBytes: vi.fn(),
      fail: vi.fn(),
      abort: vi.fn(),
      free: vi.fn(),
    }
    const host = createRustHost({ callbacks: new Map([['echo', async value => ({ value })]]) })
    await expect(runRustTask(task, host, { onEmit: emit })).resolves.toBe('done')
    expect(task.completeJson).toHaveBeenNthCalledWith(1, 0, '{"value":6}')
    expect(task.completeJson).toHaveBeenNthCalledWith(2, 1, 'null')
    expect(task.free).toHaveBeenCalledTimes(1)
  })

  it('discards an unclaimed emit when an abort races the first pull', async () => {
    const task: RustTask = {
      poll: vi.fn()
        .mockReturnValueOnce(JSON.stringify({ ops: [{ id: 0, kind: 'emit', payload: 'buffered' }], done: null }))
        .mockReturnValueOnce(JSON.stringify({
          ops: [{ id: 0, kind: 'abort', payload: 'stop' }], done: { Err: 'stop' },
        })),
      requestBody: vi.fn(() => null),
      completeJson: vi.fn(),
      completeBytes: vi.fn(),
      fail: vi.fn(),
      abort: vi.fn(),
      free: vi.fn(),
    }
    const controller = new AbortController()
    const iterator = asyncIterateRustTask(task, createRustHost(), { signal: controller.signal })
    const pull = iterator.next()
    controller.abort('stop')
    await expect(pull).rejects.toBe('stop')
    expect(task.completeJson).not.toHaveBeenCalled()
    expect(task.free).toHaveBeenCalledTimes(1)
  })

  it('cancels an injected fetch response delivered after the task was freed', async () => {
    let finishFetch!: (response: Response) => void
    const fetch = vi.fn<typeof globalThis.fetch>(() => new Promise(resolve => { finishFetch = resolve }))
    const cancel = vi.fn()
    const task: RustTask = {
      poll: vi.fn()
        .mockReturnValueOnce(JSON.stringify({ ops: [{ id: 0, kind: 'fetch', payload: {
          method: 'GET', hasBody: false, headers: [], url: origin,
        } }], done: null }))
        .mockReturnValueOnce(JSON.stringify({
          ops: [{ id: 0, kind: 'abort', payload: 'stop' }], done: { Err: 'stop' },
        })),
      requestBody: vi.fn(() => null),
      completeJson: vi.fn(),
      completeBytes: vi.fn(),
      fail: vi.fn(),
      abort: vi.fn(),
      free: vi.fn(),
    }
    const controller = new AbortController()
    const run = runRustTask(task, createRustHost({ fetch }), { signal: controller.signal })
    controller.abort('stop')
    await expect(run).rejects.toBe('stop')
    finishFetch(new Response(new ReadableStream({ cancel })))
    await Promise.resolve()
    expect(cancel).toHaveBeenCalledExactlyOnceWith('stop')
    expect(task.completeJson).not.toHaveBeenCalled()
    expect(task.free).toHaveBeenCalledTimes(1)
  })
})
