import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createServer, type RequestListener } from 'node:http'
import { tmpdir } from 'node:os'
import { isAbsolute, join, relative } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import type { HookInput } from '@alvin0/ai-agent-sdk-core/agent'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { commandHook, HookHandlerError, httpHook, loadHooksSettings } from '../src/index.ts'

let projectDir: string
const signal = new AbortController().signal
const start = { hookEventName: 'SessionStart', source: 'startup', signal } as const
const preTool: HookInput<'PreToolUse'> = {
  hookEventName: 'PreToolUse', conversationId: 'session-1', runId: 'run-1', turn: 1,
  toolName: 'Shell', toolCallId: 'call-1' as HookInput<'PreToolUse'>['toolCallId'],
  rawArguments: '{"customKey":42}', args: { customKey: 42 }, signal,
}

beforeEach(() => { projectDir = mkdtempSync(join(tmpdir(), 'sdk hooks ')) })
afterEach(() => {
  vi.unstubAllEnvs()
  rmSync(projectDir, { recursive: true, force: true })
})

function script(source: string): string {
  const path = join(projectDir, 'fixture.mjs')
  writeFileSync(path, source)
  return path
}

function command(source: string) {
  return { projectDir, command: process.execPath, args: [script(source)] }
}

describe('command hooks', () => {
  it('writes one wire object and adapts common and tool-specific output', async () => {
    const diagnostic = vi.fn()
    const hook = commandHook<'PreToolUse'>({ ...command(`
      import { readFileSync } from 'node:fs'
      const data = JSON.parse(readFileSync(0, 'utf8'))
      console.log(JSON.stringify({
        continue: false, stopReason: 'pause',
        systemMessage: JSON.stringify({ data, directory: process.env.HOOK_PROJECT_DIR }),
        extra: true,
        hookSpecificOutput: { hookEventName: 'PreToolUse', permissionDecision: 'ask',
          permissionDecisionReason: 'check', updatedInput: { changed: 1 }, additionalContext: 'take care', extra: 3 }
      }))
    `), onDiagnostic: diagnostic })
    const output = await hook(preTool)
    expect(output).toMatchObject({ continue: false, stopReason: 'pause', decision: 'ask', reason: 'check',
      updatedArgs: { changed: 1 }, additionalContext: 'take care' })
    expect(JSON.parse(output?.systemMessage ?? '{}')).toEqual({
      data: { hook_event_name: 'PreToolUse', session_id: 'session-1', run_id: 'run-1', turn: 1, cwd: projectDir,
        tool_name: 'Shell', tool_input: { customKey: 42 }, raw_arguments: '{"customKey":42}', tool_use_id: 'call-1' },
      directory: projectDir,
    })
    expect(diagnostic.mock.calls.map(([item]) => item.key)).toEqual(['extra', 'hookSpecificOutput.extra'])
  })

  it('maps exit 2 even when stdout allows and uses the event decision', async () => {
    const hook = commandHook(command(`
      console.log('{"decision":"approve"}')
      console.error('blocked')
      process.exitCode = 2
    `))
    await expect(hook(preTool)).resolves.toEqual({ decision: 'deny', reason: 'blocked' })
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'blocked' })
    await expect(hook({
      hookEventName: 'Stop', lastAssistantMessage: 'done', reason: { kind: 'completed' }, stopHookActive: false, signal,
    })).resolves.toEqual({ decision: 'block', reason: 'blocked' })
  })

  it('honors exit 2 from a child that closes stdin without reading a large payload', async () => {
    const hook = commandHook(command("process.exit(2)"))
    await expect(hook({ ...preTool, args: { payload: 'x'.repeat(2 * 1024 * 1024) } }))
      .resolves.toEqual({ decision: 'deny', reason: '' })
  })

  it('keeps an explicit exit 2 verdict when stdout exceeds the capture limit', async () => {
    const hook = commandHook({ ...command(`
      process.stdout.write('{"decision":"approve"}' + ' '.repeat(100_000))
      console.error('blocked')
      process.exitCode = 2
    `), maxOutputBytes: 64 })
    await expect(hook(preTool)).resolves.toEqual({ decision: 'deny', reason: 'blocked' })
  })

  it('keeps only complete UTF-8 characters in a capped exit 2 reason', async () => {
    const hook = commandHook({ ...command(`
      process.stderr.write('denied\u00e9\u{1f680}')
      process.exitCode = 2
    `), maxOutputBytes: 10 })
    await expect(hook(preTool)).resolves.toEqual({ decision: 'deny', reason: 'denied\u00e9' })
  })

  it('rejects oversized stdout even if the retained prefix is valid JSON', async () => {
    const hook = commandHook({ ...command(`
      process.stdout.write('{}' + ' '.repeat(100_000))
    `), maxOutputBytes: 2 })
    await expect(hook(start)).rejects.toThrow(/stdout exceeded 2 bytes/)
  })

  it('accepts JSON with CRLF and a multibyte character at the exact byte cap', async () => {
    const stdout = '{"systemMessage":"\u{1f680}"}\r\n  '
    const hook = commandHook({ ...command(`process.stdout.write(${JSON.stringify(stdout)})`),
      maxOutputBytes: Buffer.byteLength(stdout) })
    await expect(hook(start)).resolves.toEqual({ systemMessage: '\u{1f680}' })
  })

  it('does not spawn for a pre-aborted signal', async () => {
    const hook = commandHook(command(`
      import { writeFileSync } from 'node:fs'
      writeFileSync('spawned', 'yes')
    `))
    await expect(hook({ ...start, signal: AbortSignal.abort('cancelled') }))
      .rejects.toMatchObject({ name: 'HookHandlerError', cause: 'cancelled' })
    expect(existsSync(join(projectDir, 'spawned'))).toBe(false)
  })

  it('decodes UTF-8 JSON with a BOM and round-trips non-ASCII stdin', async () => {
    const hook = commandHook(command(`
      import { readFileSync } from 'node:fs'
      const { tool_input } = JSON.parse(readFileSync(0, 'utf8'))
      console.log('\uFEFF' + JSON.stringify({ systemMessage: tool_input.text }))
    `))
    await expect(hook({ ...preTool, args: { text: 'tiếng Việt 🎟' } }))
      .resolves.toEqual({ systemMessage: 'tiếng Việt 🎟' })
  })

  it('inherits parent variables and sets the project directory with Windows case-insensitivity', async () => {
    vi.stubEnv('HOOK_TEST_PARENT', 'inherited')
    vi.stubEnv('Hook_Project_Dir', 'stale')
    const hook = commandHook(command(`
      console.log(JSON.stringify({ systemMessage: process.env.HOOK_TEST_PARENT + ':' + process.env.HOOK_PROJECT_DIR }))
    `))
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'inherited:' + projectDir })
  })

  it.each(['PreToolUse', 'PermissionRequest'] as const)('keeps a block decision over allow in %s', async event => {
    const hook = commandHook(command(`
      console.log(JSON.stringify({ decision: 'block', reason: 'blocked', hookSpecificOutput: {
        hookEventName: '${event}', permissionDecision: 'allow', decision: { behavior: 'allow' }
      } }))
    `))
    await expect(hook({ ...preTool, hookEventName: event })).resolves.toEqual({ decision: 'deny', reason: 'blocked' })
  })

  it('maps a permission abort and preserves it over a conflicting allow', async () => {
    const input = { ...preTool, hookEventName: 'PermissionRequest' } as const
    const abort = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: {
        hookEventName: 'PermissionRequest', decision: { behavior: 'abort', message: 'cancelled' }
      } }))
    `))
    await expect(abort(input)).resolves.toEqual({ decision: 'abort', reason: 'cancelled' })
    const conflict = commandHook(command(`
      console.log(JSON.stringify({ decision: 'abort', reason: 'cancelled', hookSpecificOutput: {
        hookEventName: 'PermissionRequest', decision: { behavior: 'allow', updatedInput: { allowed: true } }
      } }))
    `))
    await expect(conflict(input)).resolves.toEqual({ decision: 'abort', reason: 'cancelled' })
  })

  it('preserves a top-level ask over a conflicting PreToolUse allow', async () => {
    const hook = commandHook(command(`
      console.log(JSON.stringify({ decision: 'ask', reason: 'confirm first', hookSpecificOutput: {
        hookEventName: 'PreToolUse', permissionDecision: 'allow', permissionDecisionReason: 'approved'
      } }))
    `))
    await expect(hook(preTool)).resolves.toEqual({ decision: 'ask', reason: 'confirm first' })
  })

  it('diagnoses fields that belong to a different hook event', async () => {
    const onDiagnostic = vi.fn()
    const hook = commandHook({ ...command(`
      console.log(JSON.stringify({ hookSpecificOutput: {
        hookEventName: 'SessionStart', additionalContext: 'ready', customInstructions: 'misplaced'
      } }))
    `), onDiagnostic })
    await expect(hook(start)).resolves.toEqual({ additionalContext: 'ready' })
    expect(onDiagnostic).toHaveBeenCalledWith(expect.objectContaining({ key: 'hookSpecificOutput.customInstructions' }))
  })

  it('accepts the Claude Code suppressOutput field as a no-op', async () => {
    const onDiagnostic = vi.fn()
    const hook = commandHook({
      ...command('console.log(JSON.stringify({ suppressOutput: true, systemMessage: "ready" }))'), onDiagnostic,
    })
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'ready' })
    expect(onDiagnostic).not.toHaveBeenCalled()
  })

  it('treats a model-switch confirmation request as a denial', async () => {
    const hook = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: {
        hookEventName: 'PreModelSwitch', permissionDecision: 'ask', permissionDecisionReason: 'confirmation required'
      } }))
    `))
    await expect(hook({ hookEventName: 'PreModelSwitch', toModel: 'fixture', signal }))
      .resolves.toEqual({ decision: 'deny', reason: 'confirmation required' })
  })

  it('consumes only a single JSON object and treats remaining stdout by event', async () => {
    const plain = commandHook(command("console.log('one context line')"))
    await expect(plain(start)).resolves.toEqual({ additionalContext: 'one context line' })
    await expect(plain({ hookEventName: 'PreCompact', trigger: 'manual', signal }))
      .resolves.toEqual({ customInstructions: 'one context line' })
    await expect(plain(preTool)).resolves.toBeUndefined()
    const two = commandHook(command("console.log('{}'); console.log('{}')"))
    await expect(two(start)).resolves.toEqual({ additionalContext: '{}\n{}' })
    const mismatch = commandHook(command("console.log('{\"hookSpecificOutput\":{\"hookEventName\":\"Stop\"}}')"))
    await expect(mismatch(start)).rejects.toThrow(/must match SessionStart/)
  })

  it.each(['', '[]', '42'] as const)('treats non-object command stdout %j as plain text', async stdout => {
    const hook = commandHook(command(`process.stdout.write(${JSON.stringify(stdout)})`))
    await expect(hook(start)).resolves.toEqual(stdout ? { additionalContext: stdout } : undefined)
  })

  it.each(['approve', 'block'] as const)('maps deprecated PreToolUse decision %s', async decision => {
    const hook = commandHook<'PreToolUse'>(command(
      `console.log(JSON.stringify({ decision: '${decision}', reason: 'legacy' }))`,
    ))
    const expected = decision === 'approve' ? 'allow' : 'deny'
    await expect(hook(preTool)).resolves.toEqual({ decision: expected, reason: 'legacy' })
  })

  it('maps permission allow with updated arguments and a PostToolUse replacement', async () => {
    const approve = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PermissionRequest',
        decision: { behavior: 'allow', updatedInput: { x: 1 }, message: 'approved' } } }))
    `))
    await expect(approve({ ...preTool, hookEventName: 'PermissionRequest' })).resolves.toEqual({
      decision: 'allow', reason: 'approved', updatedArgs: { x: 1 },
    })
    const replace = commandHook(command(`
      console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PostToolUse', updatedToolOutput: { x: 1 } } }))
    `))
    const result: HookInput<'PostToolUse'>['result'] = {
      content: [{ type: 'text', text: 'original' }], isError: false, value: 'original',
    }
    await expect(replace({ ...preTool, hookEventName: 'PostToolUse', result })).resolves.toEqual({
      updatedResult: [{ type: 'text', text: '{"x":1}' }],
    })
  })

  it('reports exit 1 and spawn errors as handler failures', async () => {
    const hook = commandHook(command("console.error('fixture error'); process.exitCode = 1"))
    await expect(hook(start)).rejects.toThrow(/code 1: fixture error/)
    const missing = commandHook({ command: join(projectDir, 'missing.exe') })
    await expect(missing(start)).rejects.toBeInstanceOf(HookHandlerError)
  })

  it.each(['stdout', 'stderr'] as const)('caps %s', async stream => {
    const hook = commandHook({ ...command(`process.${stream}.write('x'.repeat(100_000))`), maxOutputBytes: 512 })
    await expect(hook(start)).rejects.toThrow(new RegExp(stream + ' exceeded 512 bytes'))
  })

  it.each(['timeout', 'abort'] as const)('kills descendants on %s', async cause => {
    const parent = command(`
      import { spawn } from 'node:child_process'
      const grandchild = "const fs = require('node:fs'); fs.writeFileSync('spawned', 'yes'); "
        + "setTimeout(() => fs.writeFileSync('survivor', 'bad'), 4500)"
      spawn(process.execPath, ['-e', grandchild], { stdio: 'ignore' })
      setInterval(() => {}, 1000)
    `)
    const controller = new AbortController()
    const hook = commandHook({ ...parent, timeoutMs: cause === 'timeout' ? 3500 : 9000 })
    const message = cause === 'timeout' ? /timed out/ : /aborted/
    const outcome = hook({ ...start, signal: controller.signal }).catch((error: unknown) => error)
    try {
      await vi.waitFor(() => expect(existsSync(join(projectDir, 'spawned'))).toBe(true), { timeout: 5000 })
      if (cause === 'abort') controller.abort()
      const error = await outcome
      expect(error).toBeInstanceOf(HookHandlerError)
      expect((error as Error).message).toMatch(message)
      await delay(4650)
      expect(existsSync(join(projectDir, 'survivor'))).toBe(false)
    } finally {
      controller.abort()
      await outcome
    }
  }, 15_000)

  it('runs a native command through a shell with spaced paths and UTF-8 output', async () => {
    const program = script("console.log('tiếng Việt 🎟')")
    const shell = process.platform === 'win32' ? 'powershell' : 'bash'
    const shellCommand = (shell === 'powershell' ? '& ' : '') + `"${process.execPath}" "${program}"`
    const hook = commandHook({ projectDir, command: shellCommand, shell })
    await expect(hook(start)).resolves.toEqual({ additionalContext: 'tiếng Việt 🎟' })
  })

  it.skipIf(process.platform !== 'win32')('runs a Windows batch hook in the platform shell', async () => {
    const cmd = join(projectDir, 'check.cmd')
    writeFileSync(cmd, '@echo off\r\necho Batch refused 1>&2\r\nexit /b 2\r\n')
    const hook = commandHook({ projectDir, command: `call "${cmd}"`, shell: true })
    await expect(hook(preTool)).resolves.toEqual({
      decision: 'deny', reason: 'Batch refused',
    })
  })

  it.skipIf(process.platform !== 'win32')('preserves double quotes in PowerShell string literals', async () => {
    const hook = commandHook({ projectDir, shell: 'powershell',
      command: `[Console]::WriteLine('Snow \u96ea "quoted text"')` })
    await expect(hook(start)).resolves.toEqual({ additionalContext: 'Snow \u96ea "quoted text"' })
  })

  it.skipIf(process.platform !== 'win32')('delivers the wire payload through PowerShell to a native command', async () => {
    const program = script(`
      import { readFileSync } from 'node:fs'
      const { source } = JSON.parse(readFileSync(0, 'utf8'))
      console.log(JSON.stringify({ systemMessage: source }))
    `)
    const hook = commandHook({ projectDir, shell: 'powershell', command: `& "${process.execPath}" "${program}"` })
    await expect(hook(start)).resolves.toEqual({ systemMessage: 'startup' })
  })
})

describe('HTTP hooks', () => {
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

  it.each([
    { maxOutputBytes: undefined, limit: 1024 * 1024 },
    { maxOutputBytes: 16 * 1024, limit: 16 * 1024 },
  ])('cancels a chunked response after exceeding $limit bytes', async ({ maxOutputBytes, limit }) => {
    const closed = vi.fn()
    const chunk = Buffer.alloc(4096, ' ')
    await withServer((request, response) => {
      request.socket.once('close', closed)
      const write = () => {
        while (!response.destroyed) {
          if (!response.write(chunk)) {
            response.once('drain', write)
            return
          }
        }
      }
      response.once('close', () => response.off('drain', write))
      write()
    }, async url => {
      const hook = httpHook({ url, ...(maxOutputBytes === undefined ? {} : { maxOutputBytes }), timeoutMs: 10_000 })
      await expect(hook(start)).rejects.toThrow(
        new HookHandlerError(`HTTP hook response exceeded ${limit} bytes`),
      )
      await vi.waitFor(() => expect(closed).toHaveBeenCalled(), { timeout: 2_000 })
    })
  }, 15_000)

  it('cancels a response with an oversized content-length before acquiring a reader', async () => {
    const closed = vi.fn()
    const getReader = vi.fn()
    await withServer((request, response) => {
      request.socket.once('close', closed)
      response.writeHead(200, { 'content-length': '65' }).flushHeaders()
    }, async url => {
      const hook = httpHook({ url, maxOutputBytes: 64, timeoutMs: 1000, fetch: async (url, init) => {
        const response = await fetch(url, init)
        const body = response.body!
        const read = body.getReader.bind(body)
        vi.spyOn(body, 'getReader').mockImplementation(() => { getReader(); return read() })
        return response
      } })
      await expect(hook(start)).rejects.toThrow(new HookHandlerError('HTTP hook response exceeded 64 bytes'))
      expect(getReader).not.toHaveBeenCalled()
      await vi.waitFor(() => expect(closed).toHaveBeenCalled())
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

  it.each(['reading', 'pending'] as const)('cancels the real response body on abort with a %s custom fetch', async phase => {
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
  })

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
      const hook = httpHook({
        url, projectDir, headers: { 'X-Hook': '$HOOK_TEST_TOKEN/${HOOK_TEST_TOKEN}/left$HOOK_TEST_SECRET/${HOOK_TEST_SECRET:-fallback}' },
        allowedEnvVars: ['HOOK_TEST_TOKEN'],
      })
      await expect(hook(start)).resolves.toEqual({ additionalContext: 'hello' })
      expect(received[0]).toEqual({ method: 'POST', contentType: 'application/json', token: 'safe/safe/left/${HOOK_TEST_SECRET:-fallback}',
        body: { hook_event_name: 'SessionStart', source: 'startup', cwd: projectDir } })
      const cwd = join(projectDir, '$HOOK_TEST_TOKEN')
      mkdirSync(cwd)
      writeFileSync(join(cwd, 'settings.json'), JSON.stringify({ hooks: {
        SessionStart: [{ hooks: [{ type: 'http', url, headers: { 'X-Hook': '${HOOK_PROJECT_DIR}/$HOOK_TEST_TOKEN' },
          allowedEnvVars: ['HOOK_TEST_TOKEN'] }] }],
      } }))
      const settings = loadHooksSettings({ projectDir: cwd, files: ['settings.json'] })
      await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toEqual({ additionalContext: 'hello' })
      expect(received[1]).toMatchObject({ token: cwd + '/safe' })
      await expect(httpHook({ url: url + '/empty' })(start)).resolves.toBeUndefined()
      await expect(httpHook({ url: url + '/bad' })(start)).rejects.toThrow(/one JSON object/)
      await expect(httpHook({ url: url + '/unavailable' })(start)).rejects.toThrow(/status 503/)
      await expect(httpHook({ url: url + '/slow', timeoutMs: 100 })(start)).rejects.toBeInstanceOf(HookHandlerError)
      const requestsBeforeInvalidHeader = received.length
      vi.stubEnv('HOOK_TEST_TOKEN', 'first\r\nsecond')
      const invalidHeader = httpHook({ url, headers: { 'X-Hook': '$HOOK_TEST_TOKEN' }, allowedEnvVars: ['HOOK_TEST_TOKEN'] })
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

describe('settings loader', () => {
  it('resolves relative direct commands from the project directory', async ({ skip }) => {
    const executable = relative(projectDir, process.execPath)
    if (isAbsolute(executable)) skip()
    const program = script('console.log(JSON.stringify({ systemMessage: "ready" }))')
    writeFileSync(join(projectDir, 'settings.json'), JSON.stringify({ hooks: {
      SessionStart: [{ hooks: [{ type: 'command', command: executable, args: [relative(projectDir, program)] }] }],
    } }))
    const settings = loadHooksSettings({ projectDir, files: ['settings.json'] })
    await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toEqual({ systemMessage: 'ready' })
  })

  it('expands explicit paths and passes shell project directories as data', async () => {
    const cwd = join(projectDir, 'path $HOOK_TEST_SECRET')
    mkdirSync(cwd)
    vi.stubEnv('HOOK_TEST_SECRET', 'unexpected')
    const shell = process.platform === 'win32' ? 'powershell' : 'bash'
    const executable = (shell === 'powershell' ? '& ' : '') + `"${process.execPath}"`
    const command = executable + ' "./check.mjs" "${HOOK_PROJECT_DIR}"'
    writeFileSync(join(cwd, 'check.mjs'), 'console.log(JSON.stringify({ systemMessage: process.argv[2] }))')
    writeFileSync(join(cwd, 'settings.json'), '\uFEFF' + JSON.stringify({ hooks: {
      SessionStart: [{ hooks: [{ type: 'command', shell, command }] }],
    } }))
    const settings = loadHooksSettings({ projectDir: cwd, files: ['${HOOK_PROJECT_DIR}/settings.json'] })
    await expect(settings.SessionStart?.[0]?.handler(start)).resolves.toEqual({ systemMessage: cwd })
  })

  it('deduplicates equivalent HTTP deliveries while keeping distinct async policies', () => {
    const handler = { type: 'http', url: 'http://localhost:8123/' }
    writeFileSync(join(projectDir, 'settings.json'), JSON.stringify({ hooks: {
      SessionStart: [{ hooks: [
        handler, { ...handler, url: handler.url + '#extra', headers: { 'Content-Type': 'text/plain' } },
        { ...handler, async: true },
      ] }],
    } }))
    const settings = loadHooksSettings({ projectDir, files: ['settings.json'] })
    expect(settings.SessionStart?.map(registration => registration.async)).toEqual([false, true])
  })
  it('loads only explicit files, expands the project path, normalizes matchers and deduplicates', async () => {
    const diagnostic = vi.fn()
    const program = script("console.log(JSON.stringify({ systemMessage: process.argv[2] }))")
    const shell = process.platform === 'win32' ? 'powershell' : 'bash'
    const executable = (shell === 'powershell' ? '& ' : '') + `"${process.execPath}"`
    const command = executable + ` "${program}" "` + '${HOOK_PROJECT_DIR}"'
    const handler = { type: 'command', shell, command, timeout: 3, async: true, onFailure: 'block' }
    writeFileSync(join(projectDir, 'first.json'), JSON.stringify({ hooks: {
      PreToolUse: [{ matcher: 'Bash, Edit|Bash', hooks: [handler] }, { matcher: '^mcp__', hooks: [handler] },
        { matcher: '[', hooks: [handler] }], Notification: [{ hooks: [{ type: 'prompt' }] }], Unknown: [],
    } }))
    writeFileSync(join(projectDir, 'second.json'), JSON.stringify({ hooks: {
      PreToolUse: [{ matcher: 'Edit|Bash', hooks: [handler] }],
      SessionStart: [{ hooks: [{ type: 'http', url: 'http://127.0.0.1:1' }] }],
    } }))
    const config = loadHooksSettings({ projectDir, files: ['first.json', 'second.json'], onDiagnostic: diagnostic })
    expect(config.PreToolUse).toHaveLength(2)
    expect(config.PreToolUse?.[0]).toMatchObject({
      matcher: 'Bash|Edit', timeoutMs: 3000, async: true, onFailure: 'block',
    })
    expect(config.PreToolUse?.[1]?.matcher).toEqual(/^mcp__/)
    expect(config.SessionStart).toHaveLength(1)
    expect(diagnostic.mock.calls.map(([item]) => item.event).sort()).toEqual(['Notification', 'PreToolUse', 'Unknown'])
    await expect(config.PreToolUse?.[0]?.handler(preTool)).resolves.toEqual({ systemMessage: projectDir })
    expect(loadHooksSettings({ projectDir, files: [] })).toEqual({})
    writeFileSync(join(projectDir, 'disabled.json'), '{"disableAllHooks":true}')
    expect(loadHooksSettings({ projectDir, files: ['first.json', 'disabled.json'] })).toEqual({})
  })
})
