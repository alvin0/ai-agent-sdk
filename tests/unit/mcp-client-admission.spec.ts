import { McpClientConnection } from '@alvin0/ai-agent-sdk-mcp/client'
import { expect, it } from 'vitest'

it('reads MCP options and runtime in 65bdc1d order through close', async () => {
  const reads: string[] = []
  function capture<T extends object>(input: T): T {
    const descriptors = Object.entries(input).map(([key, value]) => [
      key, { enumerable: true, get() { reads.push(key); return value } },
    ])
    return Object.defineProperties({}, Object.fromEntries(descriptors)) as T
  }
  const options = capture({
    serverName: 'trace', toolCallTimeoutMs: 50, operationTimeoutMs: 51, closeTimeoutMs: 52,
    maxTools: 3, maxCatalogBytes: 1000, maxToolResultBytes: 1000, toolFilter: capture({ allow: ['one'], deny: [] }),
    reconnect: capture({ enabled: false, initialDelayMs: 1, maxDelayMs: 3, maxAttempts: 2 }), extra: true,
  })
  const runtime = capture({ authenticationKind: 'none', integrationFamily: 'mcp-http-client' } as const)
  Object.defineProperty(runtime, 'fallbackTransportFactory', {
    get() { reads.push('fallbackTransportFactory'); return undefined },
  })
  const connection = new McpClientConnection(options, () => { throw new Error('unexpected transport') }, runtime)
  await connection.close()
  const limits = ['serverName', 'toolCallTimeoutMs', 'operationTimeoutMs', 'closeTimeoutMs',
    'maxTools', 'maxCatalogBytes', 'maxToolResultBytes', 'toolFilter']
  expect(reads).toEqual([
    ...limits, 'allow', 'allow', 'deny', 'deny', 'reconnect', 'enabled', 'initialDelayMs', 'maxDelayMs', 'maxAttempts',
    ...limits, 'reconnect', 'extra', 'fallbackTransportFactory', 'authenticationKind', 'integrationFamily',
    'serverName', 'serverName', 'serverName',
  ])
})
