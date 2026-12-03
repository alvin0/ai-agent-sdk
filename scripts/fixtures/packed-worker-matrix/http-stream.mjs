import { createAgentRuntime, defineTool, ModelAdapter, ToolCallId } from '@alvin0/ai-agent-sdk-core'

const MAX_STREAMS = 8
const STREAM_TIMEOUT = 10_000
const RECORD_TTL = 30_000
const ROUTE = /^\/stream\/([a-f0-9]{32})(?:\/(release|status))?$/
const jobs = new Map()
const encoder = new TextEncoder()
const provider = 'http-stream-fixture'
const toolCallId = ToolCallId('http-stream-receipt')

export async function httpStreamRoute(request, context, pathname) {
  const match = ROUTE.exec(pathname)
  if (match === null) return new Response(null, { status: 404 })
  pruneExpired()
  const [, token, action] = match
  if (action !== undefined) return controlStream(request.method, jobs.get(token), action)
  if (request.method === 'DELETE') return removeStream(token)
  if (request.method !== 'GET') return new Response(null, { status: 405 })
  if (jobs.has(token)) return new Response(null, { status: 409 })
  if (jobs.size >= MAX_STREAMS) return new Response(null, { status: 429 })
  return await openStream(token, request.signal, context)
}

function controlStream(method, job, action) {
  if (job === undefined) return new Response(null, { status: 404 })
  if (action === 'status' && method === 'GET') return Response.json(job.state)
  if (action !== 'release' || method !== 'POST') return new Response(null, { status: 405 })
  if (!job.state.waiting || job.state.status !== 'running') return new Response(null, { status: 409 })
  job.state.released = true
  return new Response(null, { status: 204 })
}

function removeStream(token) {
  const job = jobs.get(token)
  if (job === undefined) return new Response(null, { status: 404 })
  job.controller.abort(new Error('Worker fixture record removed'))
  jobs.delete(token)
  return new Response(null, { status: 204 })
}

function pruneExpired() {
  const now = Date.now()
  for (const [token, job] of jobs) {
    if (now - job.startedAt >= RECORD_TTL) removeStream(token)
  }
}

function createJob() {
  return {
    controller: new AbortController(),
    startedAt: Date.now(),
    state: {
      waiting: false, released: false, transportCanceled: false, providerAborted: false,
      status: 'running', toolEffects: 0, modelCalls: 0, closed: false,
    },
  }
}

async function openStream(token, signal, context) {
  const job = createJob()
  jobs.set(token, job)
  const disconnect = () => cancelTransport(job)
  if (signal.aborted) disconnect()
  else signal.addEventListener('abort', disconnect, { once: true })
  const timeout = setTimeout(() => job.controller.abort(new Error('Worker fixture release deadline')), STREAM_TIMEOUT)
  let runtime
  try {
    runtime = await createFixtureRuntime(job.state)
    const session = createSession(runtime, job.state)
    const handle = session.stream('Run the controlled Worker stream.', { signal: job.controller.signal })
    const completion = finishRun(handle, runtime, job, timeout)
      .finally(() => signal.removeEventListener('abort', disconnect))
    context.waitUntil(completion)
    return new Response(httpBody(handle, completion, job), {
      headers: { 'content-type': 'application/x-ndjson', 'cache-control': 'no-store' },
    })
  } catch (error) {
    signal.removeEventListener('abort', disconnect)
    clearTimeout(timeout)
    jobs.delete(token)
    await runtime?.close()
    throw error
  }
}

function cancelTransport(job) {
  job.state.transportCanceled = true
  job.controller.abort(new Error('Worker HTTP client disconnected'))
}

function httpBody(handle, completion, job) {
  const iterator = handle[Symbol.asyncIterator]()
  let pending
  return new ReadableStream({
    async pull(controller) {
      // Keep the HTTP response writable while the provider is paused. Only one
      // SDK read can be outstanding, even across consecutive transport pulses.
      pending ??= nextFrame(iterator)
      let timer
      const pulse = new Promise(resolve => { timer = setTimeout(() => resolve(null), 100) })
      const frame = await Promise.race([pending, pulse]).finally(() => clearTimeout(timer))
      if (job.state.transportCanceled) return
      if (frame === null) {
        controller.enqueue(encoder.encode('\n'))
        return
      }
      pending = undefined
      if (frame === undefined) {
        controller.enqueue(line(await completion))
        controller.close()
      } else {
        controller.enqueue(line(frame))
      }
    },
    async cancel() {
      cancelTransport(job)
      await iterator.return?.()
      await completion
    },
  })
}

function line(value) {
  return encoder.encode(JSON.stringify(value) + '\n')
}

async function nextFrame(iterator) {
  while (true) {
    const next = await iterator.next()
    if (next.done) return undefined
    const event = next.value
    if (event.type === 'assistant-delta') return { type: event.type, text: event.text }
    if (event.type === 'tool-call') return { type: event.type, callId: event.callId }
    if (event.type === 'tool-result') return { type: event.type, callId: event.callId, status: event.status }
  }
}

async function finishRun(handle, runtime, job, timeout) {
  const outcome = await handle.result.then(result => ({ result }), error => ({ error }))
  try {
    const report = await handle.report
    job.state.status = report.status
    job.state.modelCalls = report.modelCalls.length
    return {
      type: 'result', status: report.status, completed: outcome.result?.completed ?? false,
      text: outcome.result?.text ?? '', modelCalls: report.modelCalls.length,
      ...(outcome.error === undefined ? {} : { errorCode: outcome.error?.code }),
    }
  } finally {
    clearTimeout(timeout)
    const report = await runtime.close()
    job.state.closed = report.unsettledRuns === 0 && report.state === 'closed'
  }
}

function createSession(runtime, state) {
  const tool = defineTool({
    name: 'confirm_receipt', description: 'Confirm the synthetic Worker receipt.', parameters: { type: 'object' },
    async execute() {
      await Promise.resolve()
      state.toolEffects++
      return { receipt: 'worker-receipt' }
    },
  })
  return runtime.agent({
    id: 'worker-stream-fixture', instructions: 'Perform the controlled synthetic turn.',
    compaction: false, tools: [tool],
  }).createSession({ runtimeLimits: { maxSteps: 3, maxToolCalls: 1 } })
}

function createFixtureRuntime(state) {
  const adapter = new WorkerStreamAdapter(state)
  return createAgentRuntime({ providers: [{
    kind: 'model-provider-plugin', apiVersion: 1, id: provider, displayName: 'Worker HTTP stream fixture',
    routes: [provider], defaultModel: { provider, id: 'fixture' },
    setup(registrar) { registrar.registerAdapter([provider], adapter) },
  }] })
}

class WorkerStreamAdapter extends ModelAdapter {
  constructor(state) { super(); this.state = state }

  async * stream(request) {
    if (this.state.toolEffects === 0) {
      yield { type: 'text-delta', index: 0, text: 'first' }
      await waitForRelease(this.state, request.signal)
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'first' } }
      yield { type: 'block-end', index: 1, block: {
        type: 'tool-call', id: toolCallId, name: 'confirm_receipt', arguments: '{}',
      } }
      yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 1 } }
      yield { type: 'finish', reason: { kind: 'tool-calls' } }
      return
    }
    const returned = request.messages.flatMap(message => message.content)
      .find(block => block.type === 'tool-result')
    if (returned?.toolCallId !== toolCallId || !returned.content[0]?.text?.includes('worker-receipt')) {
      throw new Error('Worker provider did not receive the executed tool receipt')
    }
    yield { type: 'text-delta', index: 0, text: 'second' }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'second' } }
    yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 1 } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

async function waitForRelease(state, signal) {
  state.waiting = true
  const aborted = () => { state.providerAborted = true }
  signal.addEventListener('abort', aborted, { once: true })
  try {
    // The latch is scalar state. Timers stay with the stream request rather
    // than resolving its I/O from a separate control request.
    while (!state.released) {
      signal.throwIfAborted()
      await new Promise(resolve => setTimeout(resolve, 10))
    }
    signal.throwIfAborted()
  } finally {
    state.providerAborted ||= signal.aborted
    signal.removeEventListener('abort', aborted)
    state.waiting = false
  }
}
