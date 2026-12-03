import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { setTimeout as delay } from 'node:timers/promises'

interface StreamState {
  readonly status: string
  readonly waiting: boolean
  readonly released: boolean
  readonly closed: boolean
  readonly transportCanceled: boolean
  readonly providerAborted: boolean
  readonly toolEffects: number
  readonly modelCalls: number
}

async function* frames(reader: ReadableStreamDefaultReader<Uint8Array>): AsyncGenerator<unknown> {
  const decoder = new TextDecoder('utf-8', { fatal: true })
  let buffer = ''
  let bytes = 0
  while (true) {
    const { done, value } = await reader.read()
    if (done) break
    bytes += value.length
    assert.ok(bytes <= 65_536, 'Worker streamed an oversized fixture response')
    buffer += decoder.decode(value, { stream: true })
    let newline = buffer.indexOf('\n')
    while (newline >= 0) {
      const line = buffer.slice(0, newline)
      buffer = buffer.slice(newline + 1)
      if (line.length > 0) yield JSON.parse(line)
      newline = buffer.indexOf('\n')
    }
  }
  assert.equal(buffer + decoder.decode(), '', 'Worker returned an incomplete final frame')
}

async function waitForState(url: string, ready: (state: StreamState) => boolean): Promise<StreamState> {
  const signal = AbortSignal.timeout(5_000)
  let last: StreamState | undefined
  try {
    while (true) {
      const response = await fetch(url + '/status', { signal })
      assert.equal(response.status, 200)
      last = await response.json() as StreamState
      if (ready(last)) return last
      await delay(20, undefined, { signal })
    }
  } catch (cause) {
    throw new Error(`Worker stream did not reach the expected state: ${JSON.stringify(last)}`, { cause })
  }
}

async function assertDisconnected(url: string): Promise<void> {
  const stopped = await waitForState(url, state => state.closed && state.transportCanceled)
  assert.equal(stopped.providerAborted, true)
  assert.equal(stopped.released, false)
  assert.equal(stopped.status, 'aborted')
  assert.equal(stopped.modelCalls, 1)
  assert.equal(stopped.toolEffects, 0)
}

async function exerciseStream(origin: string, cancel: boolean): Promise<void> {
  const url = origin + '/stream/' + randomUUID().replaceAll('-', '')
  const client = new AbortController()
  const response = await fetch(url, { signal: AbortSignal.any([client.signal, AbortSignal.timeout(15_000)]) })
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('content-type'), 'application/x-ndjson')
  assert.ok(response.body)
  const reader = response.body.getReader()
  try {
    const events = frames(reader)
    assert.deepEqual(await events.next(), { value: { type: 'assistant-delta', text: 'first' }, done: false })
    const held = await waitForState(url, state => state.waiting && !state.released)
    assert.equal(held.toolEffects, 0)
    if (cancel) {
      client.abort()
      await assertDisconnected(url)
      return
    }
    const release = await fetch(url + '/release', { method: 'POST', signal: AbortSignal.timeout(5_000) })
    assert.equal(release.status, 204)
    const remaining = []
    for await (const frame of events) remaining.push(frame)
    assert.deepEqual(remaining, [
      { type: 'tool-call', callId: 'http-stream-receipt' },
      { type: 'tool-result', callId: 'http-stream-receipt', status: 'completed' },
      { type: 'assistant-delta', text: 'second' },
      { type: 'result', status: 'success', completed: true, text: 'second', modelCalls: 2 },
    ])
    const finished = await waitForState(url, state => state.closed)
    assert.equal(finished.toolEffects, 1)
    assert.equal(finished.providerAborted, false)
    assert.equal(finished.transportCanceled, false)
  } finally {
    reader.releaseLock()
    const cleanup = await fetch(url, { method: 'DELETE', signal: AbortSignal.timeout(5_000) })
    assert.equal(cleanup.status, 204)
  }
}

export async function checkWorkerStreams(origin: string): Promise<void> {
  await exerciseStream(origin, false)
  await exerciseStream(origin, true)
}
