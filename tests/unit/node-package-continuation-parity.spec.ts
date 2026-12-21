import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'
import { expect, it, vi } from 'vitest'
import type { HookInput } from '@alvin0/ai-agent-sdk-core/agent'
import { HookHandlerError, httpHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'
import { parseCpuTime, sandboxSpawnOptions } from '@alvin0/ai-agent-sdk-sandbox-node'
import { fileSystemSkills } from '@alvin0/ai-agent-sdk-skill-filesystem'
import type { JSONRPCMessage, Transport } from '@modelcontextprotocol/server'
import { cli } from '../../packages/auth-node/src/common/cli.ts'
import { outgoingHeaders } from '../../packages/auth-node/src/http2/request.ts'
import { ObservedStdioTransport } from '../../packages/mcp-node-server/src/server/observed-transport.ts'
import { RecordingLogger } from './fixtures/integration-logger.ts'
import cliCases from '../fixtures/parity/auth-node/cli.json' with { type: 'json' }
import http2 from '../fixtures/parity/auth-node/http2-request.json' with { type: 'json' }
import skills from '../fixtures/parity/skill-filesystem/bundle.json' with { type: 'json' }
import hookProtocol from '../fixtures/parity/hooks-node/protocol.json' with { type: 'json' }
import hooks from '../fixtures/parity/hooks-node/settings.json' with { type: 'json' }
import sandbox from '../fixtures/parity/sandbox-node/process.json' with { type: 'json' }
import mcp from '../fixtures/parity/mcp-node-server/transport.json' with { type: 'json' }

it('replays HTTP/2 header shaping from the TypeScript recording', () => {
  const { fields } = http2
  expect(outgoingHeaders({
    ...fields, url: new URL(fields.url), headers: new Headers(fields.headers.map(([k, v]): [string, string] => [k!, v!])),
    bytes: new Uint8Array(fields.bytes), stream: undefined, signal: new AbortController().signal, redirect: 'follow',
  })).toEqual(http2.headers)
})

it('replays the recorded sandbox process formats', () => {
  for (const { input, output } of sandbox.cpu) expect(parseCpuTime(input)).toBe(output)
  expect(sandboxSpawnOptions(
    sandbox.spawn.confined as unknown as Parameters<typeof sandboxSpawnOptions>[0],
    { ...sandbox.spawn.input, stdin: 'pipe' },
  )).toEqual(sandbox.spawn.output)
})

it('replays skill tree traversal, bounded reads and telemetry', async () => {
  const root = await mkdtemp(join(tmpdir(), 'sdk-skill-bundle-'))
  try {
    const directory = join(root, 'offline')
    await mkdir(join(directory, 'references'), { recursive: true })
    await writeFile(join(directory, 'SKILL.md'), skills.skill)
    await writeFile(join(directory, 'references', 'outline.md'), skills.resource)
    const events: unknown[] = []
    const provider = fileSystemSkills({ roots: [root], onIo: event => events.push({
      ...event, path: relative(root, event.path).split('\\').join('/'),
    }) })
    const [candidate] = await provider.list({})
    const loaded = await provider.load(candidate!, {})
    const text = await provider.readResource!(candidate!, 'references/outline.md', {})
    expect({ id: candidate!.id, source: candidate!.source, resourceManifest: loaded?.resourceManifest, text, events })
      .toEqual(skills.expected)
  } finally { await rm(root, { recursive: true, force: true }) }
})

it('replays hook settings order, deduplication and diagnostics', async () => {
  const root = await mkdtemp(join(tmpdir(), 'sdk-hook-settings-'))
  try {
    const diagnostics: unknown[] = []
    await writeFile(join(root, 'fixture.json'), JSON.stringify(hooks.input))
    const config = loadHooksSettings({ projectDir: root, files: ['fixture.json'],
      onDiagnostic: value => diagnostics.push({ ...value, file: 'fixture.json' }) })
    const normalized = Object.fromEntries(Object.entries(config).map(([event, rows]) =>
      [event, rows.map(({ handler: _handler, ...config }) => config)]))
    expect(normalized).toEqual(hooks.expected)
    expect(diagnostics).toEqual(hooks.diagnostics)
  } finally { await rm(root, { recursive: true, force: true }) }
})

it('replays MCP stdio request ID reuse and completion evidence', async () => {
  const logger = new RecordingLogger()
  const transport = { async start() {}, async send() {}, async close() {} } as Transport
  const adapter = new ObservedStdioTransport(transport, logger)
  const request = { jsonrpc: '2.0', id: 11, method: 'tools/list' } as JSONRPCMessage
  transport.onmessage?.(request)
  transport.onmessage?.(request)
  await adapter.send({ jsonrpc: '2.0', id: 11, result: {} })
  expect(adapter.activeRequests).toBe(mcp.active)
  const result = logger.entries.map(({ message, fields }) => {
    const { operationId: _id, attemptId: _attempt, durationMs: _duration, integrationScope: _scope, ...row } = fields
    return { message, ...row }
  })
  expect(result).toEqual(mcp.result)
})

it('replays CLI argument handling, status and help with offline host effects', async () => {
  const originalArgs = process.argv
  const originalCode = process.exitCode
  const stdout = vi.spyOn(process.stdout, 'write').mockReturnValue(true)
  const stderr = vi.spyOn(process.stderr, 'write').mockReturnValue(true)
  try {
    for (const row of cliCases) {
      stdout.mockClear()
      stderr.mockClear()
      process.argv = ['node', 'login', ...row.args]
      await cli(row.provider as Parameters<typeof cli>[0], () => [
        ['configure', () => '{file}'],
        ['read', location => ({ location })],
      ])
      expect({
        code: process.exitCode,
        stdout: stdout.mock.calls.map(([text]) => text).join(''),
        stderr: stderr.mock.calls.map(([text]) => text).join(''),
      }).toEqual({ code: row.code, stdout: row.stdout, stderr: row.stderr })
    }
  } finally {
    process.argv = originalArgs
    process.exitCode = originalCode
    stdout.mockRestore()
    stderr.mockRestore()
  }
})

it('uses the recorded hook wire payload and preserves the custom fetch rejection', async () => {
  const url = new URL('https://offline.invalid/hook')
  const cause = { offline: true }
  const fetch = vi.fn<typeof globalThis.fetch>().mockRejectedValue(cause)
  const hook = httpHook({ url, fetch, projectDir: '/project' })
  let error: unknown
  try { await hook(hookProtocol.fields as unknown as HookInput) }
  catch (failure) { error = failure }
  expect(error).toBeInstanceOf(HookHandlerError)
  expect((error as Error).cause).toBe(cause)
  const [request, init] = fetch.mock.calls[0]!
  expect(request).toBe(url)
  expect(init).toMatchObject({ method: 'POST', redirect: 'error', body: hookProtocol.wire })
})

it('rejects an oversized hook response before acquiring the body reader', async () => {
  const reader = vi.fn()
  const cancel = vi.fn()
  const response = new Response(new ReadableStream({ cancel }), { headers: { 'content-length': '65' } })
  vi.spyOn(response.body!, 'getReader').mockImplementation(reader)
  const hook = httpHook({
    url: 'https://offline.invalid/hook', fetch: async () => response, maxOutputBytes: 64,
  })
  await expect(hook(hookProtocol.fields as unknown as HookInput)).rejects.toThrow('HTTP hook response exceeded 64 bytes')
  expect(reader).not.toHaveBeenCalled()
  expect(cancel).toHaveBeenCalled()
})
