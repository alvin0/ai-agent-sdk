import type { SdkLogger } from '@alvin0/ai-agent-sdk-core/observability'
import { InMemoryTransport } from '@modelcontextprotocol/client'
import { defineTool, ToolRegistry } from '@alvin0/ai-agent-sdk-core/tools'
import { McpClientConnection } from '@alvin0/ai-agent-sdk-mcp/client'
import { createSdkMcpServer } from '@alvin0/ai-agent-sdk-mcp/server'

const logger: SdkLogger = {
  child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {},
}

export async function recordProtocolClient() {
  const [transport, peer] = InMemoryTransport.createLinkedPair()
  const tools = new ToolRegistry()
  tools.register(defineTool({ name: 'echo', description: 'Fixture echo', parameters: { type: 'object' }, execute: () => true }))
  const server = createSdkMcpServer({ name: 'fixture', version: '1.0.0', tools })
  await server.connect(peer)
  const states: [string, number, number][] = []
  let factories = 0
  const connection = new McpClientConnection({
    serverName: 'fixture', reconnect: false,
    onStateChange: state => { states.push([state.status, state.attempt, state.catalogRevision]) },
  }, () => { factories++; return transport })
  const rejection = (promise: Promise<unknown>) =>
    promise.then(() => undefined, (error: Error) => ({ name: error.name, message: error.message }))
  try {
    const idle = await rejection(connection.refreshTools())
    const first = connection.connect()
    const joined = first === connection.connect()
    await first
    const active = connection.snapshot({ signal: new AbortController().signal, logger })
    const reason = Symbol('fixture')
    const original = await connection.withClient(async () => { throw reason })
      .then(() => false, error => error === reason)
    await connection.connect()
    const firstClose = connection.closeWithReport()
    const joinedClose = firstClose === connection.closeWithReport()
    const report = await firstClose
    const closed = await rejection(connection.connect())
    return {
      idle, joined, original, joinedClose, report, closed, factories, states,
      catalog: { revision: active.revision, names: active.tools.map(tool => tool.name) },
    }
  } finally {
    await connection.close()
    await server.close()
  }
}
