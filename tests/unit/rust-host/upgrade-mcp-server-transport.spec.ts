import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createSdkMcpHandler } from '@alvin0/ai-agent-sdk-mcp/server'
import {
  hostHeaderValidation, localhostHostValidation, localhostOriginValidation, originValidation, toNodeHandler,
} from '@alvin0/ai-agent-sdk-mcp-node-server'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'mcp_server_transport.json')
const version = '2026-07-28'
const meta = {
  'io.modelcontextprotocol/protocolVersion': version,
  'io.modelcontextprotocol/clientCapabilities': {},
  'io.modelcontextprotocol/clientInfo': { name: 'fixture', version: '1' },
}

function validation(origin: boolean, local: boolean) {
  const allowed = ['sdk.example']
  if (origin) return local ? localhostOriginValidation() : originValidation(allowed)
  return local ? localhostHostValidation() : hostHeaderValidation(allowed)
}

function check(value: string, origin: boolean, local: boolean) {
  const validate = validation(origin, local)
  const headers = origin ? { origin: value } : { host: value }
  const reply: unknown[] = []
  const response = {
    writeHead(status: number) { reply.push(status) },
    end(body: string) { reply.push(JSON.parse(body)) },
  }
  const request = { headers } as unknown as Parameters<typeof validate>[0]
  const accepted = validate(request, response as Parameters<typeof validate>[1])
  return { value, local, accepted, reply }
}

async function listen(limit: number, valid: boolean) {
  const evidence: unknown[] = []
  const capture = (_: string, fields?: Readonly<Record<string, unknown>>) => {
    if (fields?.integrationFamily === 'mcp-web-server') {
      evidence.push([fields.integrationOperation, fields.kind, fields.status ?? null, fields.errorCode ?? null])
    }
  }
  const logger = {
    child() { return this }, trace: capture, debug: capture, info: capture,
    warn: capture, error: capture, fatal: capture,
  }
  const errors: string[] = []
  const handler = createSdkMcpHandler({ name: 'limited', version: '1', logger }, {
    maxSubscriptions: limit, keepAliveMs: 1000, onerror(e) { errors.push(e.message) },
  })
  const notifications = { toolsListChanged: true, promptsListChanged: true, resourcesListChanged: true }
  const params = valid ? { notifications, _meta: meta } : { _meta: meta }
  const method = 'subscriptions/listen'
  const request = new Request('https://fixture.example/mcp', {
    method: 'POST', headers: {
      'content-type': 'application/json', accept: 'application/json, text/event-stream',
      'mcp-protocol-version': version, 'mcp-method': method,
    }, body: JSON.stringify({ jsonrpc: '2.0', id: 4, method, params }),
  })
  try {
    const response = await handler.fetch(request)
    handler.notify.toolsChanged()
    await handler.close()
    const text = await response.text()
    const mime = response.headers.get('content-type')
    const records = text.split('\n').filter(line => line.startsWith('data:')).map(line => JSON.parse(line.slice(5)))
    const replies: unknown[] = records.length ? records : [JSON.parse(text)]
    return { status: response.status, mime, replies, errors, evidence }
  } finally {
    await handler.close()
  }
}

async function oversized(declared: boolean) {
  const chunks: string[] = []
  let status
  let connection
  let reads = 0
  const request = {
    method: 'POST', headers: declared ? { 'content-length': '5' } : {},
    async *[Symbol.asyncIterator]() { reads++; yield Buffer.from('12345') },
  }
  const response = {
    on() { return this },
    writeHead(code: number, headers: Record<string, string>) { status = code; connection = headers.connection },
    write(data: Uint8Array) { chunks.push(Buffer.from(data).toString()); return true },
    end() {},
  }
  const handler = toNodeHandler({ async fetch() { throw new Error('not admitted') } }, { maxRequestBodySize: 4 })
  await handler(request, response as unknown as Parameters<typeof handler>[1])
  return { status, connection, reads, response: JSON.parse(chunks.join('')) }
}

it('checks MCP authorities and records HTTP subscription limits and public evidence', async () => {
  const hosts = ['localhost:8000', '[::1]:7000', '', ':', 'SDK.example:81', 'other.example']
  const origins = ['http://127.0.0.1', 'https://sdk.example', 'null', '', 'http://other.example']
  const observed = {
    hosts: hosts.flatMap(value => [true, false].map(local => check(value, false, local))),
    origins: origins.flatMap(value => [true, false].map(local => check(value, true, local))),
    body: [await oversized(true), await oversized(false)],
    listen: await listen(1, true),
    refused: await listen(0, true),
    invalid: await listen(1, false),
  }
  expect(observed).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
