import { expect, it } from 'vitest'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'

const model = 'gpt-6-luna'
function transport() {
  // One frame produces block-start and text-delta in the same read.
  const packet = ['A'].map(content =>
    'data: ' + JSON.stringify({ choices: [{ index: 0, delta: { content } }] }) + '\n\n')
  const bytes = new TextEncoder().encode(packet.join(''))
  return {
    apiKey: 'offline', api: 'chat-completions' as const,
    fetch: async () => new Response(new ReadableStream<Uint8Array>({
      start(controller) { controller.enqueue(bytes); controller.close() },
    }, { highWaterMark: 0 }), { headers: { 'content-type': 'text/event-stream' } }),
  }
}

function ending(error: unknown, reason: unknown) {
  if (error === reason) return 'caller'
  if (!(error instanceof Error)) return String(error)
  return [error.name, error.message, Reflect.get(error, 'code'), error.cause === reason]
}

it('keeps a model stream ending when the caller aborts between rows from one read', async () => {
  const adapter = openAiAdapter(transport())
  const abort = new AbortController()
  const stream = adapter.stream({ provider: 'openai', model, messages: [], signal: abort.signal })
  const trace: unknown[] = []
  try {
    for await (const chunk of stream) {
      trace.push(chunk)
      if (!abort.signal.aborted) abort.abort(new Error('stop here'))
    }
    trace.push('done')
  } catch (error) { trace.push(ending(error, abort.signal.reason)) }
  expect(trace).toEqual([
    { type: 'block-start', blockType: 'text', index: 0 },
    ['ModelError', 'OpenAI request aborted by caller', 'ABORTED', false],
  ])
})
