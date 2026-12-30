import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createAgentCardFromDefinition } from '@alvin0/ai-agent-sdk-a2a/server'
import { createA2AAgentLink } from '@alvin0/ai-agent-sdk-a2a/client'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_cancel.json')
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const agentCard = createAgentCardFromDefinition(definition, { url: 'https://peer.example/rpc' })
const message = { messageId: 'reply', contextId: 'ctx', role: 'ROLE_AGENT', parts: [{ text: 'response' }] }

async function trace(mode: string) {
  const calls: string[] = []
  const stop = new AbortController()
  const link = await createA2AAgentLink({
    agentCard, timeoutMs: mode === 'deadline' ? 40 : 1000, maxTransportBytes: mode === 'limit' ? 1 : 65536,
    onStreamEvent() {
      if (mode === 'between') {
        calls.push('event')
        stop.abort(new Error('caller stopped'))
      }
    },
    async fetch(input, init) {
      const { id } = await new Request(input, init).json() as { id: number }
      const event = JSON.stringify({ id, jsonrpc: '2.0', result: { message } })
      let delivered = false
      const body = new ReadableStream<Uint8Array>({
        pull(controller) {
          if (delivered) return new Promise<void>(() => {})
          delivered = true
          calls.push('read')
          if (mode === 'signal') stop.abort(new Error('caller stopped'))
          if (mode === 'signal' || mode === 'deadline') return new Promise<void>(() => {})
          controller.enqueue(new TextEncoder().encode(('data: ' + event + '\n\n').repeat(mode === 'between' ? 2 : 1)))
          if (mode === 'success') controller.close()
          return undefined
        },
        cancel() { calls.push('cancel') },
      }, { highWaterMark: 0 })
      return new Response(body, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  try {
    const result = await link.send({
      teamId: 't', sender: 'a', senderAgentId: 'a', messageId: 'm',
      signal: stop.signal, content: [{ type: 'text', text: 'x' }],
    })
    return { mode, calls, text: result.text }
  } catch (error) {
    return { mode, calls, error: error instanceof Error ? error.message : String(error) }
  }
}

it('cancels interrupted response readers once and lets completed bodies close normally', async () => {
  const cases = []
  for (const mode of ['signal', 'deadline', 'limit', 'success', 'between']) cases.push(await trace(mode))
  expect(cases).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
