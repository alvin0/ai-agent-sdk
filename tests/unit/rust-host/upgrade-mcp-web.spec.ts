import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent, defineTool, ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { createSdkMcpHandler } from '@alvin0/ai-agent-sdk-mcp/server'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'mcp_web.json')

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

function setup() {
  const events: unknown[] = []
  const trace: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new TextAdapter())
  const agent = defineAgent({ id: 'support', provider: 'test', model: 'scripted', instructions: 'Answer clearly.' })
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'echo', description: 'Repeat a word', parameters: { type: 'object' },
    parse: raw => raw, execute: () => { trace.push('execute'); return 'done' },
  }))
  const handler = createSdkMcpHandler({
    name: 'agents', version: '1.0', tools,
    approvals: { async request() { trace.push('ask'); return 'deny' } },
    interceptors: [{ name: 'review', async before() { trace.push('review'); return { kind: 'ask', reason: 'test' } } }],
    agents: [{
      name: 'ask', agent,
      createSession({ conversationId, request }) {
        trace.push([conversationId, request.era, request.authInfo?.clientId])
        return agent.createSession({ registry, ...(conversationId === undefined ? {} : { conversationId }) })
      },
    }],
  }, { bus: { publish(event: unknown) { events.push(event) } } })
  return { events, trace, handler }
}

type Alter = { method?: string, mime?: string, accept?: string }

async function invoke(handler: ReturnType<typeof createSdkMcpHandler>, body: unknown, alter: Alter = {}) {
  const headers = {
    'content-type': alter.mime ?? 'application/json', accept: alter.accept ?? 'application/json, text/event-stream',
  }
  const request = new Request('https://fixture.example/mcp', {
    method: alter.method ?? 'POST', headers, body: JSON.stringify(body),
  })
  const response = await handler.fetch(request, { authInfo: { token: 'fake', clientId: 'reader', scopes: ['read'] } })
  const text = await response.text()
  const source = text.split("\n").find(line => line.startsWith("data:"))?.slice(5) ?? text
  const normalized = source.replace(/"traceId":"[a-f0-9]{32}"/g, '"traceId":"observed"')
  const reply: unknown = normalized ? JSON.parse(normalized) : null
  return { status: response.status, type: response.headers.get('content-type'), reply }
}

it('publishes MCP notifications and serves tools, approvals and agents over HTTP', async () => {
  const { events, trace, handler } = setup()
  const rpc = { jsonrpc: '2.0', id: 'one' }
  const replies = []
  try {
    replies.push(await invoke(handler, { ...rpc, method: 'tools/list' }))
    for (const params of [
      { name: 'ask', arguments: { input: 'help', conversationId: 'previous' } },
      { name: 'echo', arguments: {} },
      { name: 'ask', arguments: {} },
    ]) replies.push(await invoke(handler, { ...rpc, method: 'tools/call', params }))
    replies.push(await invoke(handler, { jsonrpc: '2.0', method: 'notifications/initialized' }))
    for (const options of [{ accept: 'application/json' }, { mime: 'text/plain' }, { method: 'PUT' }]) {
      replies.push(await invoke(handler, { ...rpc, method: 'tools/list' }, options))
    }
    handler.notify.toolsChanged()
    handler.notify.promptsChanged()
    handler.notify.resourcesChanged()
    handler.notify.resourceUpdated('data:,test')
  } finally { await handler.close() }
  const report = { replies, trace, events }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
