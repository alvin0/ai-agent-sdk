import { expect, it, vi } from 'vitest'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { frames, letters } from './upgrade-stream-pipeline-fixture'

const encoder = new TextEncoder()

function body() {
  const closed: number[] = []
  let feed!: ReadableStreamDefaultController<Uint8Array>
  const data = new ReadableStream<Uint8Array>({
    start(controller) { feed = controller },
    cancel() { closed.push(performance.now()) },
  })
  return {
    send(frame: string) { feed.enqueue(encoder.encode(frame)) },
    fetch: async () => new Response(data, { headers: { 'content-type': 'text/event-stream' } }),
    closed,
  }
}

async function receive(fetch: typeof globalThis.fetch, seen: string[], signal?: AbortSignal) {
  const adapter = openAiAdapter({ apiKey: 'fixture', fetch, streamIdleTimeoutMs: 73 })
  try {
    const stream = adapter.stream({
      ...(signal ? { signal } : {}),
      provider: 'openai', model: 'gpt-6-luna', messages: [createTextMessage('hi')],
    })
    for await (const part of stream) {
      if (part.type === 'text-delta') seen.push(part.text)
    }
    return 'done'
  } catch (err) {
    return (err as { code: string }).code
  }
}

it('retires the old provider deadline and measures silence from the latest frame', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date', 'performance'] })
  try {
    const input = body()
    const seen: string[] = []
    const done = receive(input.fetch, seen)
    await vi.advanceTimersByTimeAsync(0)
    for (const row of frames('responses').slice(0, 4)) {
      input.send(row)
      await vi.advanceTimersByTimeAsync(13)
    }
    expect(seen).toEqual(letters)
    await vi.advanceTimersByTimeAsync(59)
    expect(input.closed).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    // The original async generator completes its pending body read before closing.
    if (!input.closed.length) input.send(frames('responses')[1]!)
    await vi.advanceTimersByTimeAsync(0)
    expect(await done).toBe('TIMEOUT')
    expect(input.closed).toEqual([112])
    expect(vi.getTimerCount()).toBe(0)
  } finally {
    vi.useRealTimers()
  }
})

it('ignores a late timer callback after the caller cancels the replacement read', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date', 'performance'] })
  const alarms = vi.spyOn(globalThis, 'setTimeout')
  try {
    const input = body()
    const seen: string[] = []
    const caller = new AbortController()
    const done = receive(input.fetch, seen, caller.signal)
    await vi.advanceTimersByTimeAsync(0)
    const initial = alarms.mock.calls.find(([, ms]) => ms === 73)![0] as () => void
    for (const row of frames('responses').slice(0, 2)) {
      input.send(row)
      await vi.advanceTimersByTimeAsync(10)
    }
    caller.abort()
    await vi.advanceTimersByTimeAsync(0)
    if (!input.closed.length) input.send(frames('responses')[2]!)
    await vi.advanceTimersByTimeAsync(0)
    expect(await done).toBe('ABORTED')
    await vi.advanceTimersByTimeAsync(100)
    initial()
    await vi.advanceTimersByTimeAsync(100)
    expect(input.closed).toEqual([20])
    expect(seen).toEqual(['A'])
    expect(vi.getTimerCount()).toBe(0)
  } finally {
    alarms.mockRestore()
    vi.useRealTimers()
  }
})
