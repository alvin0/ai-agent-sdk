import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { createMcpServer } from '../../packages/mcp-server/src/preferred/server.ts'

const source = new URL('../fixtures/parity/mcp/preferred-body.json', import.meta.url)
const cases = JSON.parse(readFileSync(source, 'utf8')) as Array<{
  limit: number; chunks: string[]; declared?: string; expected?: unknown
}>

it('replays MCP Web server byte admission and body cleanup from TypeScript', async () => {
  for (const fixture of cases) {
    let reads = 0, cancelled = 0
    const encoder = new TextEncoder()
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        const chunk = fixture.chunks[reads++]
        if (chunk === undefined) controller.close()
        else controller.enqueue(encoder.encode(chunk))
      },
      cancel() { cancelled++ },
    }, { highWaterMark: 0 })
    const headers = new Headers({ 'content-type': 'application/json', accept: 'application/json, text/event-stream' })
    if (fixture.declared !== undefined) headers.set('content-length', fixture.declared)
    const request = new Request('https://fixture.invalid/mcp', { method: 'POST', body, duplex: 'half', headers } as RequestInit)
    const response = await createMcpServer({ id: 'parity', maxRequestBytes: fixture.limit }).handle(request)
    const expected = { status: response.status, body: await response.text(), reads, cancelled, locked: request.body!.locked }
    expect(expected).toEqual(fixture.expected)
  }
})
