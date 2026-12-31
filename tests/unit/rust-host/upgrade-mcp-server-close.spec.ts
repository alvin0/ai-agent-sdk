import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { createMcpServer, serveMcpStdio } from '../../../packages/mcp-node-server/src/index.ts'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'mcp_server_close.json')

type Transport = { onmessage?: (value: unknown) => void, send: (value: unknown) => Promise<void> }
const wire = vi.hoisted(() => ({
  fail: false, count: 0, inner: {} as Transport, transport: {} as Transport,
}))

vi.mock('@modelcontextprotocol/server/stdio', () => ({
  StdioServerTransport: class {
    constructor() { wire.inner = this }
    async send() {}
  },
  serveStdio(_factory: unknown, options: { transport: Transport }) {
    wire.transport = options.transport
    wire.transport.onmessage = () => undefined
    return { async close() {
      wire.count++
      if (wire.fail) throw new Error('private failure')
    } }
  },
}))

async function run(mode: string) {
  const evidence: unknown[] = []
  const capture = (_: string, fields?: Readonly<Record<string, unknown>>) => {
    if (fields?.integrationFamily === 'mcp-stdio-server') {
      evidence.push([fields.integrationOperation, fields.kind, fields.status ?? null, fields.errorCode ?? null])
    }
  }
  const logger = {
    child() { return this }, trace: capture, debug: capture, info: capture,
    warn: capture, error: capture, fatal: capture,
  }
  wire.fail = mode === 'failed'
  wire.count = 0
  const handle = serveMcpStdio(createMcpServer({ id: 'host' }), { closeTimeoutMs: 25, logger })
  if (!wire.fail) wire.inner.onmessage?.({ jsonrpc: '2.0', id: 3, method: 'tools/list' })
  if (mode === 'ok') await wire.transport.send({ jsonrpc: '2.0', id: 3, result: { tools: [] } })
  const signal = mode === 'abort' ? AbortSignal.abort() : new AbortController().signal
  const first = await handle.close({ signal })
  const again = await handle.close()
  return { first, same: first === again, count: wire.count, evidence }
}

it('settles standard stream shutdown exactly once and preserves cleanup evidence', async () => {
  const outcomes = { ok: await run('ok'), failed: await run('failed'),
    timeout: await run('timeout'), abort: await run('abort') }
  expect(outcomes).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
