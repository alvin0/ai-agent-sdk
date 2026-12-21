import { createAgentRuntime, createTextMessage, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineTool } from '@alvin0/ai-agent-sdk-core/tools'
import {
  codexAdapter, codexPlugin, memoryCodexAuthStore, memoryCodexCredentialStore,
} from '@alvin0/ai-agent-sdk-provider-codex'

// The endpoint and outputs here use synthetic, offline responses.
const model = 'gpt-6-luna'
const tokens = { id_token: 'fixture', access_token: 'test-fixture', refresh_token: 'fixture', account_id: 'account' }
const singleText = 'Name the color blue.'
const agentText = 'Use add to add 17 and 25.'
const instructions = 'Call add once, then output exactly RESULT=<sum>.'
const toolSpec = {
  name: 'add', description: 'Add two integers.',
  parameters: { type: 'object' as const, properties: { a: { type: 'integer' }, b: { type: 'integer' } },
    required: ['a', 'b'], additionalProperties: false },
}
const usage = { input_tokens: 10, output_tokens: 4, total_tokens: 14 }

function textFrames(text: string) {
  return [
    { type: 'response.output_item.added', item: { id: 'message', type: 'message' } },
    { type: 'response.output_text.delta', item_id: 'message', delta: text },
    { type: 'response.output_item.done', item: { id: 'message', type: 'message',
      content: [{ type: 'output_text', text }] } },
    { type: 'response.completed', response: { usage } },
  ]
}

const call = { id: 'fc_1', type: 'function_call', call_id: 'call_1', name: 'add' }
export const responses = [
  textFrames('blue'),
  [
    { type: 'response.output_item.added', item: { ...call, arguments: '' } },
    { type: 'response.function_call_arguments.delta', item_id: call.id, delta: '{"a":17,"b":25}' },
    { type: 'response.output_item.done', item: { ...call, arguments: '{"a":17,"b":25}' } },
    { type: 'response.completed', response: { usage } },
  ],
  textFrames('RESULT=42'),
].map(frames => frames.map(frame => `data: ${JSON.stringify(frame)}\n\n`).join(''))

export async function replayCodex() {
  const requests: { url: string; body: string }[] = []
  const options = {
    models: [{ id: model }],
    promptCacheKey: 'p3-codex-parity',
    fetch: (async (url, init) => {
      const response = responses[requests.length]
      if (response === undefined) throw new Error('Unexpected Codex request')
      requests.push({ url: String(url), body: String(init?.body) })
      return new Response(response, { headers: { 'content-type': 'text/event-stream' } })
    }) satisfies typeof fetch,
  }
  const adapter = codexAdapter({ ...options, authStore: memoryCodexAuthStore({ tokens }) })
  const chunks: StreamChunk[] = []
  for await (const chunk of adapter.stream({
    provider: 'codex', model, messages: [createTextMessage(singleText)],
  })) chunks.push(chunk)

  const calls: unknown[] = []
  const runtime = await createAgentRuntime({
    providers: [codexPlugin({ ...options, authStore: memoryCodexCredentialStore({ tokens }) })],
  })
  try {
    const session = runtime.agent({
      id: 'parity-add', model: { provider: 'codex', id: model }, mode: 'basic', maxTurns: 3,
      instructions, compaction: false,
      tools: [defineTool({
        ...toolSpec,
        execute(input) {
          const { a, b } = input as { a: number; b: number }
          calls.push(input)
          return { sum: a + b }
        },
      })],
    }).createSession()
    try {
      const { completed, text } = await session.run(agentText)
      if (!completed || text !== 'RESULT=42' || calls.length !== 1) throw new Error('Incomplete Codex fixture run')
      return JSON.parse(JSON.stringify({ responses, requests, chunks, completed, text, calls }))
    } finally { await session.close() }
  } finally { await runtime.close() }
}
