import { once } from 'node:events'
import { createSecureServer } from 'node:http2'
import { expect, it } from 'vitest'
import { Http2SessionPool } from '../../packages/auth-node/src/http2/pool.ts'
import fixture from '../fixtures/parity/auth-node/http2-pool.json'
import { cert, key } from './fixtures/node-http2.ts'

it('replays peer SETTINGS reservations and pool cancellation from TypeScript', async () => {
  const server = createSecureServer({ key, cert, settings: { maxConcurrentStreams: fixture.remote } })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const pool = new Http2SessionPool({
    maxStreamsPerSession: 100, idleTimeoutMs: 30_000, connectTimeoutMs: 2000,
    connect: { rejectUnauthorized: false, servername: 'localhost' },
  })
  try {
    const address = server.address()
    if (!address || typeof address === 'string') throw new Error('missing fixture socket')
    const origin = 'https://127.0.0.1:' + address.port
    const leases = await Promise.all(Array.from({ length: fixture.requests }, () => pool.acquire(origin)))
    const sessions = new Set(leases.map(lease => lease.session))
    const counts = [...sessions].map(session => leases.filter(lease => lease.session === session).length)
    counts.sort((left, right) => left - right)
    const controller = new AbortController()
    const reason = new Error('probe cancelled')
    controller.abort(reason)
    const abort = await pool.acquire(origin, controller.signal).catch(error => error)
    for (const lease of leases) lease.release()
    await pool.close()
    const closed = await pool.acquire(origin).catch((error: Error) => ({ name: error.name, message: error.message }))
    expect({ counts, sameAbort: abort === reason, closed }).toEqual({
      counts: fixture.counts, sameAbort: fixture.sameAbort, closed: fixture.closed,
    })
  } finally {
    await pool.close()
    await new Promise<void>(resolve => { server.close(() => resolve()) })
  }
})
