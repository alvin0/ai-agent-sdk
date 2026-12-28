import assert from 'node:assert/strict'
import { setImmediate as tick } from 'node:timers/promises'
import { model } from './agents.mjs'

function responseFrames() {
  const item = { id: 'item', type: 'message', role: 'assistant' }
  const part = { type: 'output_text', text: 'word', annotations: [] }
  const message = { ...item, status: 'completed', content: [part] }
  const response = { id: 'response', model }
  const position = { output_index: 0, item_id: item.id, content_index: 0 }
  const usage = { input_tokens: 3, output_tokens: 1, total_tokens: 4 }
  const events = [
    { type: 'response.created', response },
    { type: 'response.output_item.added', output_index: 0, item: { ...item, content: [] } },
    { type: 'response.content_part.added', ...position, part: { ...part, text: '' } },
    { type: 'response.output_text.delta', ...position, delta: part.text },
    { type: 'response.output_text.done', ...position, text: part.text },
    { type: 'response.output_item.done', output_index: 0, item: message },
    { type: 'response.completed', response: { ...response, status: 'completed', output: [message], usage } },
  ]
  return events.map(event => 'event: ' + event.type + '\ndata: ' + JSON.stringify(event) + '\n\n')
}

// One pull per SSE frame. Charge creation, encoding and the simulated delay
// to the mock, never the consumer's time between pulls.
function mockFetch(clock) {
  const frames = responseFrames()
  const encoder = new TextEncoder()
  return async (url, init) => {
    const start = performance.now()
    assert.match(String(url), /\/responses$/)
    clock.requests.push(JSON.parse(init.body))
    let i = 0
    const stream = new ReadableStream({
      async pull(controller) {
        const pullStart = performance.now()
        await tick()
        if (i < frames.length) controller.enqueue(encoder.encode(frames[i++]))
        else controller.close()
        clock.mockMs += performance.now() - pullStart
      },
    }, { highWaterMark: 0 })
    const response = new Response(stream, { headers: { 'content-type': 'text/event-stream' } })
    clock.mockMs += performance.now() - start
    return response
  }
}

function start(sdk, fetch) {
  const plugin = sdk.openAiPlugin({ apiKey: 'offline', fetch })
  return sdk.createAgentRuntime({ providers: [plugin] })
}

async function http(sdk) {
  const clock = { mockMs: 0, requests: [] }
  const rt = await start(sdk, mockFetch(clock))
  return {
    clock,
    async measure() {
      clock.requests = []
      const agent = rt.agent({ id: 'http', instructions: 'Read.', model: { provider: 'openai', id: model } })
      const session = agent.createSession({})
      try {
        const { text, endReason, usage, message, completed, stopReason } = await session.run('hi')
        const result = { text, endReason, usage, content: message.content, completed, stopReason }
        assert.equal(result.text, 'word')
        assert.equal(clock.requests.length, 1)
        return { result, requests: clock.requests }
      } finally {
        await session.close()
      }
    },
    close: () => rt.close(),
  }
}

function startup(sdk) {
  return {
    async measure() {
      const rt = await start(sdk, () => assert.fail('Unexpected request during startup'))
      const providers = rt.providers()
      const closed = await rt.close()
      assert.equal(closed.state, 'closed')
      return { providers, closed }
    },
  }
}

async function embedding(sdk, count) {
  class Adapter extends sdk.EmbeddingAdapter {
    async embedBatch({ items }) {
      const vectors = items.map(({ index }) => ({
        index, values: Array.from({ length: 32 }, (_, d) => ((index + d) % 127) / 128),
      }))
      return { vectors, usage: { inputTokens: items.length, totalTokens: items.length } }
    }
  }
  const plugin = sdk.defineEmbeddingProviderPlugin({
    id: 'fixture', displayName: 'Fixture', routes: ['fixture'],
    setup(registrar) { registrar.registerEmbeddingAdapter(new Adapter()) },
  })
  const rt = await sdk.createAgentRuntime({ providers: [plugin] })
  const embedder = rt.embeddingModel({ provider: 'fixture', model: 'local', dimensions: 32 })
  const values = Array.from({ length: count }, (_, i) => 'Document ' + i + '. ' + 'words of a passage '.repeat(12))
  return {
    async measure() {
      const output = await embedder.embedMany({ values, purpose: 'retrieval-document' })
      assert.equal(output.embeddings.length, count)
      return output
    },
    close: () => rt.close(),
  }
}

export const runtime = {
  'runtime-http': http,
  'start-runtime': startup,
  'embedMany-3': sdk => embedding(sdk, 3),
  'embedMany-256': sdk => embedding(sdk, 256),
}
