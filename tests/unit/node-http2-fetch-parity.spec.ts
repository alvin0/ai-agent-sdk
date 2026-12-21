import { afterEach, expect, it } from 'vitest'
import fixture from '../fixtures/parity/auth-node/http2-fetch.json'
import { cleanupHttp2Fixtures, client, h2Server } from './fixtures/node-http2.ts'

afterEach(cleanupHttp2Fixtures)

it('replays the HTTP/2 redirect, fallback exception and closed-client behavior', async () => {
  const server = await h2Server((stream) => {
    stream.respond({ ':status': fixture.redirect.status, location: fixture.redirect.location })
    stream.end('redirect')
  })
  const failure = { marker: 'fallback failed' }
  const captured: object[] = []
  const fetch = client({
    fallback: async (input, init) => {
      captured.push({
        url: String(input),
        method: init?.method,
        headers: Object.fromEntries(new Headers(init?.headers)),
        hasBody: init?.body !== undefined,
      })
      throw failure
    },
  })
  const error = await fetch(server.origin + '/redirect', fixture.request).catch((error: unknown) => error)
  expect({ captured, sameFailure: error === failure }).toEqual(fixture.fallback)

  await fetch.close()
  const closed: unknown = await fetch(fixture.redirect.location).catch((error: unknown) => error)
  expect(closed).toBeInstanceOf(TypeError)
  expect(closed).toMatchObject(fixture.closed)
})
