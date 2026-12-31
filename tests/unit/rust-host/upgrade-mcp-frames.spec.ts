import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { PassThrough } from 'node:stream'
import { StdioServerTransport } from '@modelcontextprotocol/server/stdio'
import { serveSdkMcpStdio } from '@alvin0/ai-agent-sdk-mcp-node-server'
import { expect, it } from 'vitest'
import { defineAgent, defineTool, ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { createSdkMcpHandler } from '@alvin0/ai-agent-sdk-mcp/server'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'mcp_frames.json')

class TextAdapter extends ModelAdapter {
  async * stream(_options: GenerateOptions): AsyncIterable<StreamChunk> {
    yield { type: 'text-delta', index: 0, text: 'Agent answer over MCP.' }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Agent answer over MCP.' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }

  override resolveModel(provider: string, model: string): Promise<ResolvedModelInfo> {
    const medium = ReasoningEffortId('medium')
    return Promise.resolve({
      provider, id: model, name: model,
      reasoning: { efforts: [{ id: medium, name: 'medium' }], defaultEffort: medium },
    })
  }
}

const ping = { jsonrpc: '2.0', id: 2, method: 'ping' }
const init = {
  ...ping, id: 1, method: 'initialize',
  params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'c', version: '1' } },
}
const note = { jsonrpc: '2.0', method: 'notifications/initialized' }
const invoke = { ...ping, method: 'tools/call', id: 6 }
const result = { jsonrpc: '2.0', id: 4, result: {} }
const slow = { ...invoke, id: 'pending', params: { name: 'slow' } }
const cancel = { jsonrpc: '2.0', method: 'notifications/cancelled', params: { requestId: 'pending', reason: 'enough' } }
const version = 'mcp-protocol-version'
const cases: [unknown, Record<string, string>?][] = [
  [ping], [[ping, { ...ping, id: 'next' }]], [[note, ping, result]], [[note, note]], [[]], [[ping, { bad: true }]],
  ['{"broken":'], [{ foo: 1 }], [{ ...ping, jsonrpc: '1.0' }], [{ ...ping, id: 1.5 }], [{ ...ping, id: null }],
  [{ ...ping, method: 'nope' }], [result], [note], [ping, { [version]: '1999-01-01' }],
  [ping, { [version]: '2025-06-18' }], [ping, { [version]: '2026-07-28' }],
  [ping, { 'content-type': 'Application/JSON; charset=utf-8' }], [init],
  [{ ...init, params: { ...init.params, protocolVersion: '2024-10-07' } }], [{ ...init, params: undefined }],
  [{ ...invoke, params: { name: 'zz', arguments: {} } }], [{ ...invoke, params: {} }],
  [{ ...invoke, params: { name: 'echo' } }], [{ ...ping, params: false }], [{ ...ping, id: '' }],
  [{ ...invoke, params: { name: 'echo', arguments: 'bad' } }], [[init, ping]],
  [{ ...ping, id: 0 }], [{ jsonrpc: '2.0', id: 'r', error: { code: -32000, message: 'bad' } }],
]
function web(errors: string[]) {
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'echo', description: 'd', parameters: { type: 'object' }, parse: raw => raw, execute: () => 'done',
  }))
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new TextAdapter())
  const agent = defineAgent({ id: 'support', provider: 'test', model: 'scripted', instructions: 'Answer clearly.' })
  const agents = [{ name: 'ask', agent, createSession() { return agent.createSession({ registry }) } }]
  return createSdkMcpHandler({ name: 's', version: '1', tools, agents }, { onerror(e) { errors.push(e.message) } })
}
function replies(source: string): unknown[] {
  if (!source) return []
  const frames = source.split('\n').filter(line => line.startsWith('data:'))
  return frames.length ? frames.map(line => JSON.parse(line.slice(5))) : [JSON.parse(source)]
}
async function http() {
  const errors: string[] = []
  const handler = web(errors)
  const rows = []
  const base = { accept: 'application/json, text/event-stream', 'content-type': 'application/json' }
  async function post(message: unknown, extra = {}) {
    const headers = { ...base, ...extra }
    const body = typeof message === 'string' ? message : JSON.stringify(message)
    const request = new Request('https://fixture.example/mcp', { method: 'POST', headers, body })
    const response = await handler.fetch(request)
    const mime = response.headers.get('content-type')
    const output = { status: response.status, mime, replies: replies(await response.text()), errors: errors.splice(0) }
    return { body, headers, output }
  }
  try {
    for (const [message, headers] of cases) rows.push(await post(message, headers))
    const fresh = await post({ ...invoke, params: { name: 'ask', arguments: { input: 'hi' } } })
    const reply = fresh.output.replies[0] as { result: { structuredContent: { conversationId: string } } }
    const { conversationId } = reply.result.structuredContent
    return { rows, fresh: typeof conversationId === 'string' && conversationId.length > 0 }
  } finally {
    await handler.close()
  }
}

function barrier() {
  let release!: () => void
  const promise = new Promise<void>(resolve => { release = resolve })
  return { promise, release }
}
function slowTool() {
  const start = barrier()
  const finish = barrier()
  const replied = barrier()
  const stopped = barrier()
  const trace: string[] = []
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'slow', description: 'd', parameters: { type: 'object' }, parse: raw => raw,
    async execute(_, context) {
      start.release()
      context.signal?.addEventListener('abort', () => {
        const reason: unknown = context.signal?.reason
        trace.push(String(reason instanceof Error ? reason.message : reason))
        stopped.release()
      })
      await Promise.race([finish.promise, stopped.promise])
      return 'done'
    },
  }))
  return { start, finish, replied, stopped, tools, trace }
}

async function stdio(abort: boolean) {
  const { start, finish, replied, stopped, tools, trace } = slowTool()
  const input = new PassThrough()
  const output = new PassThrough()
  const issues: string[] = []
  const options = { name: 's', version: '1', tools, operationTimeoutMs: 200 }
  const server = serveSdkMcpStdio(options, {
    transport: new StdioServerTransport(input, output), onerror(e) { issues.push(e.name) },
  })
  const ids: unknown[] = []
  const complete = barrier()
  output.on('data', (data: Buffer) => {
    for (const line of data.toString().split('\n').filter(Boolean)) {
      const packet = JSON.parse(line) as { id: unknown }
      ids.push(packet.id)
      if (packet.id === 2) replied.release()
      if (packet.id === 'pending' || packet.id === 'after') complete.release()
    }
  })
  const write = (value: unknown) => input.write(JSON.stringify(value) + '\n')
  try {
    write(init)
    write(note)
    await new Promise(resolve => setTimeout(resolve, 260))
    input.write('\n{"oops":\n')
    for (const invalid of [{ foo: 1 }, [ping], result]) write(invalid)
    write(slow)
    await start.promise
    if (abort) write(cancel)
    write(ping)
    await replied.promise
    if (abort) {
      await stopped.promise
      write({ ...ping, id: 'after' })
    }
    finish.release()
    await complete.promise
    return { ids: ids.slice(), trace: trace.slice(), reported: issues.length > 0 }
  } finally {
    await server.close()
    input.destroy()
    output.destroy()
  }
}

async function session() {
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new TextAdapter())
  const agent = defineAgent({ id: 'support', provider: 'test', model: 'scripted', instructions: 'Answer clearly.' })
  const original = agent.createSession({ registry })
  const id = original.conversationId
  const snapshot = original.snapshot()
  await original.close()
  const resumed = agent.resumeSession({ registry, snapshot })
  try {
    return { fresh: !!id, restored: resumed.conversationId === id }
  } finally {
    await resumed.close()
  }
}

it('serves batches and interleaved stdio messages across invalid input, idle time and cancellation', async () => {
  const observed = { session: await session(), http: await http(), ping: await stdio(false), cancel: await stdio(true) }
  expect(observed).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
