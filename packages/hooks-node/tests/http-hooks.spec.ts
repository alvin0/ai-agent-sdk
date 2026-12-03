import { once } from 'node:events'
import { mkdirSync, writeFileSync } from 'node:fs'
import { createServer, type RequestListener, type ServerResponse } from 'node:http'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { HookHandlerError, httpHook, loadHooksSettings } from '../src/index.ts'
import { preTool, projectDir, start, useProjectFixture } from './hook-fixtures.ts'

useProjectFixture()

async function withServer(listener: RequestListener, run: (url: string) => Promise<void>): Promise<void> {
  const server = createServer(listener)
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const address = server.address()
  if (!address || typeof address === 'string') throw new Error('Missing port')
  try {
    await run(`http://127.0.0.1:${address.port}`)
  } finally {
    const closed = once(server, 'close')
    server.close()
    server.closeAllConnections()
    await closed
  }
}

function streamChunks(response: ServerResponse, chunk: Buffer): void {
  function write() {
    while (!response.destroyed) {
      if (!response.write(chunk)) {
        response.once('drain', write)
        return
      }
    }
  }

  function removeDrainListener() {
    response.off('drain', write)
  }

  response.once('close', removeDrainListener)
  write()
}

function fetchTrackingReader(getReader: () => void): typeof fetch {
  return async function trackedFetch(url, init) {
    const response = await fetch(url, init)
    const body = response.body!
    const read = body.getReader.bind(body)
    function readBody() {
      getReader()
      return read()
    }
    vi.spyOn(body, 'getReader').mockImplementation(readBody)
    return response
  }
}

async function expectSettingsHeader(url: string, received: unknown[]): Promise<void> {
  const cwd = join(projectDir, '$HOOK_TEST_TOKEN')
  mkdirSync(cwd)
  writeFileSync(join(cwd, 'settings.json'), JSON.stringify({ hooks: {
    SessionStart: [{ hooks: [{ type: 'http', url, headers: { 'X-Hook': '${HOOK_PROJECT_DIR}/$HOOK_TEST_TOKEN' },
      allowedEnvVars: ['HOOK_TEST_TOKEN'] }] }],
  } }))
  const settings = loadHooksSettings({ projectDir: cwd, files: ['settings.json'] })
  await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toEqual({ additionalContext: 'hello' })
  expect(received[1]).toMatchObject({ token: cwd + '/safe' })
}

describe('HTTP hooks', () => {
  it.each([
    { maxOutputBytes: undefined, limit: 1024 * 1024 },
    { maxOutputBytes: 16 * 1024, limit: 16 * 1024 },
  ])('cancels a chunked response after exceeding $limit bytes', async ({ maxOutputBytes, limit }) => {
    const closed = vi.fn()
    const chunk = Buffer.alloc(4096, ' ')
    const expectClosed = () => expect(closed).toHaveBeenCalled()
    await withServer((request, response) => {
      request.socket.once('close', closed)
      streamChunks(response, chunk)
    }, async url => {
      const hook = httpHook({ url, ...(maxOutputBytes === undefined ? {} : { maxOutputBytes }), timeoutMs: 10_000 })
      await expect(hook(start)).rejects.toThrow(
        new HookHandlerError(`HTTP hook response exceeded ${limit} bytes`),
      )
      await vi.waitFor(expectClosed, { timeout: 2_000 })
    })
  }, 15_000)

  it('cancels a response with an oversized content-length before acquiring a reader', async () => {
    const closed = vi.fn()
    const getReader = vi.fn()
    const expectClosed = () => expect(closed).toHaveBeenCalled()
    await withServer((request, response) => {
      request.socket.once('close', closed)
      response.writeHead(200, { 'content-length': '65' }).flushHeaders()
    }, async url => {
      const hook = httpHook({ url, maxOutputBytes: 64, timeoutMs: 1000, fetch: fetchTrackingReader(getReader) })
      await expect(hook(start)).rejects.toThrow(new HookHandlerError('HTTP hook response exceeded 64 bytes'))
      expect(getReader).not.toHaveBeenCalled()
      await vi.waitFor(expectClosed)
    })
  })

  it('accepts a UTF-8 response exactly at the byte cap', async () => {
    const systemMessage = 'Xin chào 🌱'
    const body = JSON.stringify({ systemMessage })
    const maxOutputBytes = Buffer.byteLength(body)
    await withServer((_request, response) => {
      response.writeHead(200, { 'content-length': maxOutputBytes }).end(body)
    }, async url => {
      await expect(httpHook({ url, maxOutputBytes })(start)).resolves.toEqual({ systemMessage })
    })
  })

  it.each([0, -1, NaN, 1.5])('rejects an invalid maxOutputBytes value of %s', maxOutputBytes => {
    expect(() => httpHook({ url: 'http://127.0.0.1', maxOutputBytes }))
      .toThrow(new HookHandlerError('maxOutputBytes must be a positive integer'))
  })

  it.each(['reading', 'pending'] as const)(
    'cancels the real response body on abort with a %s custom fetch',
    async phase => {
      const closed = vi.fn()
      const server = createServer((_request, response) => {
        response.on('close', closed)
        response.writeHead(200).write('{')
      })
      server.listen(0, '127.0.0.1')
      await once(server, 'listening')
      const address = server.address()
      if (!address || typeof address === 'string') throw new Error('Missing port')
      const release = Promise.withResolvers<void>()
      const ready = Promise.withResolvers<Response>()
      const controller = new AbortController()
      const hook = httpHook({ url: `http://127.0.0.1:${address.port}`, fetch: async (url, init) => {
        const response = await fetch(url, { ...init, signal: undefined })
        ready.resolve(response)
        if (phase === 'pending') await release.promise
        return response
      } })
      const outcome = hook({ ...start, signal: controller.signal })
      try {
        const response = await ready.promise
        if (phase === 'reading') await vi.waitFor(() => expect(response.body?.locked).toBe(true))
        controller.abort('cancelled')
        await expect(outcome).rejects.toMatchObject({ name: 'HookHandlerError', cause: 'cancelled' })
        release.resolve()
        await vi.waitFor(() => expect(closed).toHaveBeenCalled())
      } finally {
        release.resolve()
        server.close()
        server.closeAllConnections()
        await once(server, 'close')
      }
    },
  )

  it('rejects cross-origin redirects before forwarding headers or the wire payload', async () => {
    const redirected = vi.fn()
    const target = createServer((_request, response) => { redirected(); response.writeHead(204).end() })
    const source = createServer((_request, response) => {
      const address = target.address()
      if (!address || typeof address === 'string') throw new Error('Missing target port')
      response.writeHead(307, { location: 'http://127.0.0.1:' + address.port }).end()
    })
    try {
      target.listen(0, '127.0.0.1')
      await once(target, 'listening')
      source.listen(0, '127.0.0.1')
      await once(source, 'listening')
      const address = source.address()
      if (!address || typeof address === 'string') throw new Error('Missing source port')
      const hook = httpHook({ url: 'http://127.0.0.1:' + address.port, headers: { authorization: 'fixture' } })
      await expect(hook(preTool)).rejects.toBeInstanceOf(HookHandlerError)
      expect(redirected).not.toHaveBeenCalled()
    } finally {
      await Promise.all([source, target].filter(server => server.listening).map(async server => {
        const closed = once(server, 'close')
        server.close()
        server.closeAllConnections()
        await closed
      }))
    }
  })

  it('POSTs wire JSON, restricts header interpolation and handles real responses', async () => {
    const received: unknown[] = []
    const server = createServer(async (request, response) => {
      const chunks: Buffer[] = []
      for await (const chunk of request) chunks.push(Buffer.from(chunk))
      received.push({
        method: request.method, contentType: request.headers['content-type'], token: request.headers['x-hook'],
        body: JSON.parse(Buffer.concat(chunks).toString()) })
      if (request.url === '/empty') response.writeHead(204).end()
      else if (request.url === '/unavailable') response.writeHead(503).end('unavailable')
      else if (request.url === '/bad') response.end('[]')
      else if (request.url !== '/slow') {
        const hookSpecificOutput = { hookEventName: 'SessionStart', additionalContext: 'hello' }
        response.end(JSON.stringify({ hookSpecificOutput }))
      }
    })
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    const address = server.address()
    if (!address || typeof address === 'string') throw new Error('Missing port')
    const url = `http://127.0.0.1:${address.port}`
    try {
      vi.stubEnv('HOOK_TEST_TOKEN', 'safe')
      vi.stubEnv('HOOK_TEST_SECRET', 'hidden')
      const header = '$HOOK_TEST_TOKEN/${HOOK_TEST_TOKEN}/left$HOOK_TEST_SECRET/${HOOK_TEST_SECRET:-fallback}'
      const hook = httpHook({
        url, projectDir, headers: { 'X-Hook': header },
        allowedEnvVars: ['HOOK_TEST_TOKEN'],
      })
      await expect(hook(start)).resolves.toEqual({ additionalContext: 'hello' })
      expect(received[0]).toEqual({
        method: 'POST',
        contentType: 'application/json',
        token: 'safe/safe/left/${HOOK_TEST_SECRET:-fallback}',
        body: { hook_event_name: 'SessionStart', source: 'startup', cwd: projectDir },
      })
      await expectSettingsHeader(url, received)
      await expect(httpHook({ url: url + '/empty' })(start)).resolves.toBeUndefined()
      await expect(httpHook({ url: url + '/bad' })(start)).rejects.toThrow(/one JSON object/)
      await expect(httpHook({ url: url + '/unavailable' })(start)).rejects.toThrow(/status 503/)
      await expect(httpHook({ url: url + '/slow', timeoutMs: 100 })(start)).rejects.toBeInstanceOf(HookHandlerError)
      const requestsBeforeInvalidHeader = received.length
      vi.stubEnv('HOOK_TEST_TOKEN', 'first\r\nsecond')
      const invalidHeader = httpHook({
        url, headers: { 'X-Hook': '$HOOK_TEST_TOKEN' }, allowedEnvVars: ['HOOK_TEST_TOKEN'],
      })
      await expect(invalidHeader(start)).rejects.toBeInstanceOf(HookHandlerError)
      expect(received).toHaveLength(requestsBeforeInvalidHeader)
    } finally {
      server.close()
      server.closeAllConnections()
      await once(server, 'close')
    }
    await expect(httpHook({ url })(start)).rejects.toBeInstanceOf(HookHandlerError)
  })

  it('expands the settings project placeholder without allowing the bare header variable', async () => {
    const received = vi.fn()
    const server = createServer((request, response) => {
      received(request.headers['x-dir'], request.headers['x-bare'])
      response.writeHead(204).end()
    })
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    const address = server.address()
    if (!address || typeof address === 'string') throw new Error('Missing port')
    try {
      const url = `http://127.0.0.1:${address.port}`
      const headers = { 'X-Dir': '${HOOK_PROJECT_DIR}', 'X-Bare': 'prefix/$HOOK_PROJECT_DIR' }
      writeFileSync(join(projectDir, 'settings.json'), JSON.stringify({ hooks: {
        SessionStart: [{ hooks: [{ type: 'http', url, headers }] }],
      } }))
      const settings = loadHooksSettings({ projectDir, files: ['settings.json'] })
      await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toBeUndefined()
      expect(received).toHaveBeenCalledWith(projectDir, 'prefix/')
    } finally {
      server.close()
      server.closeAllConnections()
      await once(server, 'close')
    }
  })
})
