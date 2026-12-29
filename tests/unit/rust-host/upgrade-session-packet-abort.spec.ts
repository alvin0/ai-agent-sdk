import { expect, it } from 'vitest'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { openAiAdapter, openAiPlugin } from '@alvin0/ai-agent-sdk-provider-openai'

const model = 'gpt-6-luna'
function transport(tail = '') {
  // Both deltas arrive before the first public yield. The end of the response arrives only after the packet.
  const packet = ['A', 'B'].map(content =>
    'data: ' + JSON.stringify({ choices: [{ index: 0, delta: { content } }] }) + '\n\n')
  const bytes = new TextEncoder().encode(packet.join('') + tail)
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

it('keeps a runtime stream ending when the caller aborts on the first text in a packet', async () => {
  const runtime = await createAgentRuntime({ providers: [openAiPlugin(transport())] })
  const session = runtime.agent({ id: 'test', instructions: 'Read.', model: { provider: 'openai', id: model } })
    .createSession({})
  const abort = new AbortController()
  const trace: unknown[] = []
  const stream = session.stream('hi', { signal: abort.signal })
  try {
    for await (const event of stream) {
      trace.push(event.type === 'assistant-delta' ? [event.type, event.text] : event.type)
      if (event.type === 'assistant-delta' && !abort.signal.aborted) abort.abort(new Error('stop here'))
    }
    trace.push('done')
    const { text, endReason } = await stream.result
    trace.push([text, endReason])
  } catch (error) { trace.push(ending(error, abort.signal.reason)) }
  finally { await session.close(); await runtime.close() }
  expect(trace).toEqual([
    'turn-start', 'step-start', ['assistant-delta', 'A'], 'text-end', 'step-end',
    'assistant-message', 'assistant-text', 'error', 'done',
    ['AgentRunError', 'Agent run did not complete', 'AGENT_RUN_FAILED', false],
  ])
})

it.each(['run', 'stream', 'reader'] as const)('preserves abort timing for a session %s', async mode => {
  const runtime = await createAgentRuntime({ providers: [openAiPlugin(transport())] })
  const session = runtime.agent({ id: 'test', instructions: 'Read.', model: { provider: 'openai', id: model } })
    .createSession({})
  const abort = new AbortController()
  const trace: unknown[] = []
  function see(source: string, event: { type: string }) {
    if (event.type !== 'assistant-delta') return
    trace.push([source, Reflect.get(event, 'text')])
    if (source === (mode === 'reader' ? 'reader' : 'observer')) abort.abort(new Error('stop here'))
  }
  const options = { signal: abort.signal, onEvent: (event: { type: string }) => see('observer', event) }
  try {
    if (mode === 'run') await session.run('hi', options)
    else {
      const stream = session.stream('hi', options)
      for await (const event of stream) see('reader', event)
      await stream.result
    }
    trace.push('done')
  } catch (error) { trace.push(ending(error, abort.signal.reason)) }
  finally { await session.close(); await runtime.close() }
  const failure = ['AgentRunError', 'Agent run did not complete', 'AGENT_RUN_FAILED', false]
  if (mode === 'stream') {
    expect(trace).toEqual([['reader', 'A'], ['reader', 'B'],
      ['AgentRunError', 'Agent run did not complete', 'STREAM_CLOSED', true]])
  } else expect(trace).toEqual([[mode === 'run' ? 'observer' : 'reader', 'A'], failure])
})

it('stops a runtime HTTP listener before the buffered second row even with a complete ending', async () => {
  const source = transport('data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n')
  const runtime = await createAgentRuntime({ providers: [openAiPlugin(source)] })
  const session = runtime.agent({ id: 'test', instructions: 'Read.', model: { provider: 'openai', id: model } })
    .createSession({})
  const abort = new AbortController()
  const trace: string[] = []
  try {
    await expect(session.run('hi', { signal: abort.signal, onEvent(event) {
      if (event.type !== 'assistant-delta') return
      trace.push(event.text)
      abort.abort(new Error('stop at the first row'))
    } })).rejects.toMatchObject({ code: 'AGENT_RUN_FAILED' })
  } finally { await session.close(); await runtime.close() }
  expect(trace).toEqual(['A'])
})
