import recording from '../fixtures/parity/mcp-node-server/n4-observed.json' with { type: 'json' }
import type { JSONRPCMessage, Transport } from '@modelcontextprotocol/server'
import { expect, it } from 'vitest'
import { ObservedStdioTransport } from '../../packages/mcp-node-server/src/server/observed-transport.ts'

it('replays observed transport dispatch and idle settlement', async () => {
  const calls: unknown[] = []
  const failure = { kind: 'write failed' }
  let shouldFail = false
  const inner: Transport = {
    async start() { calls.push('start') },
    async send(message) {
      calls.push(['send', message])
      if (shouldFail) throw failure
    },
    async close() { calls.push('close'); this.onclose?.() },
  }
  const observed = new ObservedStdioTransport(inner)
  observed.onclose = () => { calls.push(['closed', observed.activeRequests]) }
  observed.onmessage = message => { calls.push(['received', message, observed.activeRequests]) }
  await observed.start()
  const request = (id: number): JSONRPCMessage => ({ id, jsonrpc: '2.0', method: 'tools/list' })
  const response = (id: number): JSONRPCMessage => ({ id, jsonrpc: '2.0', result: {} })
  inner.onmessage?.(request(1))
  const idle = observed.whenIdle().then(() => { calls.push(['idle', observed.activeRequests]) })
  await observed.send(response(1))
  await idle
  inner.onmessage?.(request(2))
  shouldFail = true
  await expect(observed.send(response(2))).rejects.toBe(failure)
  inner.onmessage?.(request(3))
  await observed.close()
  expect({ calls, active: observed.activeRequests }).toEqual(recording)
})
