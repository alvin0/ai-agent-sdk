import recording from '../fixtures/parity/a2a/n4-rpc-transport.json' with { type: 'json' }
import type { AgentCard, SendMessageRequest } from '@a2a-js/sdk'
import { expect, it } from 'vitest'
import { RustJsonRpcFactory } from '../../packages/a2a/src/client/rpc-transport.ts'
import rpc from '../fixtures/parity/a2a/rpc.json'

it('replays RPC fetch, SSE early return, and error response handling', async () => {
  const ok = rpc.find(row => !row.stream)!
  const frames = [`data: ${ok.wire}\r\n\r\n`]
  const aborted = new Error('fixture cancelled')
  let cleanup = 0
  const requests: unknown[] = []
  const bodies = [
    new Response(new ReadableStream({
      start(controller) { for (const frame of frames) controller.enqueue(new TextEncoder().encode(frame)) },
      cancel() { cleanup += 1 },
    }), { headers: { 'content-type': 'text/event-stream; charset=utf-8' } }),
    new Response('not json', { status: 503, statusText: 'Unavailable' }),
    new Response('data: {\n\n', { headers: { 'content-type': 'text/event-stream' } }),
  ]
  const factory = new RustJsonRpcFactory(async (url, options) => {
    requests.push({ url, headers: options?.headers, body: options?.body })
    const response = bodies.shift()
    if (!response) throw aborted
    return response
  }, false)
  const transport = await factory.create('https://example.org/', { supportedInterfaces: [] } as unknown as AgentCard)
  const input = ok.input as unknown as SendMessageRequest
  const values: unknown[] = []
  for await (const value of transport.sendMessageStream(input)) {
    values.push(value)
    break
  }
  const fault = (error: unknown) => {
    expect(error).toBeInstanceOf(Error)
    const { name, message, cause } = error as Error
    return { name, message, cause: cause instanceof Error ? { name: cause.name, message: cause.message } : null }
  }
  const http = await transport.sendMessage(input).catch(fault)
  const malformed = await transport.sendMessageStream(input)[Symbol.asyncIterator]().next().catch(fault)
  await expect(transport.sendMessage(input)).rejects.toBe(aborted)
  const actual = JSON.parse(JSON.stringify({ frames, values, cleanup, requests, http, malformed }))
  expect(actual).toEqual(recording)
})
