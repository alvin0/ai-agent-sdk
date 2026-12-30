import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { afterEach, expect, it } from 'vitest'
import { cleanupHttp2Fixtures, client, h2Server } from '../fixtures/node-http2.ts'

const folder = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(folder, 'http_session_limits.json')
afterEach(cleanupHttp2Fixtures)

async function concurrent(maxStreamsPerSession: number) {
  const release: (() => void)[] = []
  const calls: unknown[] = []
  const peer = await h2Server((stream, headers) => {
    const path = String(headers[':path'])
    calls.push(path)
    stream.respond({ ':status': 200, 'x-ticket': path })
    stream.write('begin')
    release.push(() => stream.end(path))
  })
  const fetch = client({ maxStreamsPerSession })
  const first = await fetch(peer.origin + '/one')
  const second = await fetch(peer.origin + '/two')
  release.forEach(finish => finish())
  const bodies = [await first.text(), await second.text()]
  return { maxStreamsPerSession, calls, bodies, sessions: peer.sessions(), peak: peer.peakStreamsPerSession() }
}

function refusal(options: { maxStreamsPerSession?: number, fallbackTtlMs?: number }) {
  try {
    client(options)
    throw Error('unexpected success')
  } catch (error) {
    return (error as Error).message
  }
}

it('bounds simultaneous streams per session until the body is released', async () => {
  const rows = [await concurrent(1), await concurrent(2)]
  const invalid = [refusal({ maxStreamsPerSession: 0 }), refusal({ fallbackTtlMs: 0 })]
  const report = { rows, invalid }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
