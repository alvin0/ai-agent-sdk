import { appendFileSync } from 'node:fs'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { expect, it } from 'vitest'

const deltaCount = 16_000
const frame = 'data: {"choices":[{"index":0,"delta":{"content":"x"}}]}\n\n'
const finish = 'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n'

it.skipIf(process.env.SDK_MEASURE_JS_GLUE !== '1')('measures a complete 16,000-delta provider stream', async () => {
  const encode = new TextEncoder()
  const data = encode.encode(frame.repeat(deltaCount) + finish)
  const adapter = openAiAdapter({
    api: 'chat-completions',
    apiKey: 'fixture',
    fetch: async () => new Response(data, { headers: { 'content-type': 'text/event-stream' } }),
  })
  const samples = []
  for (let iteration = 0; iteration < 3; iteration++) {
    const start = performance.now()
    let count = 0
    for await (const chunk of adapter.stream({
      provider: 'openai', model: 'gpt-6-luna', messages: [createTextMessage('fixture')],
    })) {
      if (chunk.type === 'text-delta') count++
    }
    samples.push(performance.now() - start)
    expect(count).toBe(deltaCount)
  }
  samples.sort((a, b) => a - b)
  const output = JSON.stringify({ backend: process.env.SDK_TEST_RUST_BACKEND, samples, median: samples[1] })
  const file = process.env.SDK_JS_GLUE_MEASURE_FILE
  if (file) appendFileSync(file, output + '\n')
  console.info('provider-stream-ms', output)
})
