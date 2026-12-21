import { afterEach, expect, it, vi } from 'vitest'
import { captureInputSchema } from '../../packages/mcp-server/src/server/input-schema.ts'
import { createOperationScope, raceWithSignal } from '../../packages/mcp-server/src/server/advanced-support.ts'
import { callAgent, callRuntimeAgent } from '../../packages/mcp-server/src/server/advanced-calls.ts'
import type { RuntimeAgent } from '@alvin0/ai-agent-sdk-core/agent'

afterEach(() => { vi.useRealTimers() })

it('reuses fresh catalog snapshots only while their owner and schema contents match', async () => {
  const owner = {}
  const first = { type: 'object' as const, properties: { value: { type: 'number' as const } }, required: ['value'] }
  const captured = captureInputSchema(first, owner)
  expect(captureInputSchema(structuredClone(first), owner)).toBe(captured)
  expect(await captured['~standard'].validate({ value: 2 })).toEqual({ value: { value: 2 } })
  const changed = { ...first, properties: { value: { type: 'string' as const } } }
  const revised = captureInputSchema(changed, owner)
  expect(revised).not.toBe(captured)
  expect(await revised['~standard'].validate({ value: 2 })).toHaveProperty('issues')
  expect(await revised['~standard'].validate({ value: 'two' })).toEqual({ value: { value: 'two' } })
  expect(await captured['~standard'].validate({ value: 2 })).toEqual({ value: { value: 2 } })
})

it('captures frozen schemas without allowing validation metadata to modify caller inputs', async () => {
  const properties = Object.freeze({ value: Object.freeze({ type: 'number' as const }) })
  const source = Object.freeze({ type: 'object' as const, properties })
  const captured = captureInputSchema(source)
  expect(await captured['~standard'].validate({ value: 'invalid' })).toHaveProperty('issues')
  expect(source).toEqual({ type: 'object', properties: { value: { type: 'number' } } })
})

it('owns each operation deadline until its invocation releases it', async () => {
  vi.useFakeTimers()
  const parent = new AbortController()
  const first = createOperationScope(parent.signal, 10)
  const second = createOperationScope(parent.signal, 20)
  first.dispose()
  expect(vi.getTimerCount()).toBe(1)
  await vi.advanceTimersByTimeAsync(20)
  expect(first.signal.aborted).toBe(false)
  expect(second.signal.reason).toMatchObject({ name: 'TimeoutError' })
  second.dispose()
  expect(vi.getTimerCount()).toBe(0)
})

it('preserves parent cancellation and releases its listener when a scope finishes', () => {
  vi.useFakeTimers()
  const parent = new AbortController()
  const scope = createOperationScope(parent.signal, 30_000)
  const removed = vi.spyOn(scope.signal, 'removeEventListener')
  const reason = new Error('caller stopped')
  parent.abort(reason)
  expect(scope.signal.reason).toBe(reason)
  scope.dispose()
  expect(removed).toHaveBeenCalledWith('abort', expect.any(Function))
  expect(vi.getTimerCount()).toBe(0)
})

it('preserves native parent propagation when a prior listener stops event propagation', async () => {
  vi.useFakeTimers()
  const parent = new AbortController()
  parent.signal.addEventListener('abort', event => { event.stopImmediatePropagation() })
  const scope = createOperationScope(parent.signal, 30_000)
  scope.signal.addEventListener('abort', event => { event.stopImmediatePropagation() })
  const pending = raceWithSignal(new Promise(() => {}), scope.signal, 10)
  const reason = new Error('caller stopped')
  const rejected = expect(pending).rejects.toBe(reason)
  parent.abort(reason)
  await vi.advanceTimersByTimeAsync(10)
  await rejected
  expect(vi.getTimerCount()).toBe(0)
})

it('rejects durations that the previous native timeout could not represent', () => {
  expect(() => createOperationScope(new AbortController().signal, 0x1_0000_0000)).toThrow(RangeError)
})

it('observes an already-started rejection when cancellation wins before the race begins', async () => {
  const parent = new AbortController()
  const reason = new Error('caller stopped')
  parent.abort(reason)
  await expect(raceWithSignal(Promise.reject(new Error('late rejection')), parent.signal, 10)).rejects.toBe(reason)
})

it('bounds teardown of already-started work after cancellation', async () => {
  vi.useFakeTimers()
  const parent = new AbortController()
  parent.abort(new Error('caller stopped'))
  const pending = raceWithSignal(new Promise(() => {}), parent.signal, 10)
  const rejected = expect(pending).rejects.toThrow('caller stopped')
  await vi.advanceTimersByTimeAsync(10)
  await rejected
  expect(vi.getTimerCount()).toBe(0)
})

it('honors cancellation before invoking a runtime agent', async () => {
  const parent = new AbortController()
  parent.abort(new Error('caller stopped'))
  const generate = vi.fn(async () => { throw new Error('must not start') })
  const result = await callRuntimeAgent({ name: 'fixture', version: '1' }, {
    name: 'fixture', agent: { generate } as unknown as RuntimeAgent,
  }, { input: 'local fixture' }, { mcpReq: { id: 1, signal: parent.signal } } as never)
  expect(result.isError).toBe(true)
  expect(generate).not.toHaveBeenCalled()
})

it('keeps cancellation during asynchronous session creation from starting the session', async () => {
  const parent = new AbortController()
  const run = vi.fn(async () => { throw new Error('must not start') })
  const session = { definition: { id: 'agent' }, run }
  const definition = {
    name: 'fixture', agent: { id: 'agent' },
    createSession: async () => {
      queueMicrotask(() => parent.abort(new Error('caller stopped while session was created')))
      return session
    },
  }
  const result = await callAgent({ name: 'fixture', version: '1' }, {
    definition, request: { era: 'modern' },
  } as never, { input: 'local fixture' }, { mcpReq: { id: 1, signal: parent.signal } } as never)
  expect(result.isError).toBe(true)
  expect(run).not.toHaveBeenCalled()
})

it('releases each snapshot on rejection before connect, explicit close, and client abort', async () => {
  const { createSdkMcpServer, createSdkMcpHandler } = await import('../../packages/mcp-server/src/server/advanced.ts')
  const { ToolRegistry } = await import('@alvin0/ai-agent-sdk-core/tools')
  const signals: AbortSignal[] = []
  class Catalog extends ToolRegistry {
    experimentalForRequest(signal: AbortSignal) { signals.push(signal); return this }
  }
  const tools = new Catalog()
  tools.register({ name: 'read', description: 'Read', execute: () => true, parameters: {
    type: 'object', properties: { key: { type: 'string', 'x-mcp-header': 'key' } },
  } })
  const options = { name: 'test', version: '1', tools }
  const url = 'https://mcp.example.test/'
  const controller = new AbortController()
  const requestInfo = new Request(url, { signal: controller.signal })
  const direct = createSdkMcpServer(options, { era: 'modern', requestInfo })
  const aborted = createSdkMcpServer(options, { era: 'modern', requestInfo })
  await direct.close()
  expect.soft(signals.map(signal => signal.aborted)).toEqual([true, false])
  controller.abort()
  expect(signals[1]?.aborted).toBe(true)
  await aborted.close()
  const handler = createSdkMcpHandler(options)
  const version = '2026-07-28'
  try {
    for (let id = 1; id <= 2; id++) {
      const response = await handler.fetch(new Request(url, { method: 'POST', headers: {
        'content-type': 'application/json', 'mcp-protocol-version': version, 'mcp-method': 'tools/call', 'mcp-name': 'read',
      }, body: JSON.stringify({ jsonrpc: '2.0', id, method: 'tools/call', params: { name: 'read', arguments: { key: 'a' },
        _meta: { 'io.modelcontextprotocol/protocolVersion': version, 'io.modelcontextprotocol/clientCapabilities': {} },
      } }) }))
      expect(response.status).toBe(400)
      expect(signals).toHaveLength(2 + id)
      expect.soft(signals.at(-1)?.aborted).toBe(true)
    }
  } finally { await handler.close() }
})

it('keys a validator by the same detached properties it validates despite inherited serialization hooks', async () => {
  const owner = {}
  const field = { type: 'number' as 'number' | 'string' }
  const input = { type: 'object' as const, properties: { field } }
  const numeric = captureInputSchema(input, owner)
  Object.setPrototypeOf(field, { toJSON: () => ({ type: 'number' }) })
  field.type = 'string'
  const string = captureInputSchema(input, owner)
  expect(string).not.toBe(numeric)
  expect(await string['~standard'].validate({ field: 1 })).toHaveProperty('issues')
  let reads = 0
  Object.defineProperty(field, 'type', { get: () => ++reads === 1 ? 'number' : 'string' })
  const current = captureInputSchema(Object.freeze(input), owner)
  expect(reads).toBe(1)
  expect(await current['~standard'].validate({ field: 1 })).toEqual({ value: { field: 1 } })
  expect(await captureInputSchema(input, owner)['~standard'].validate({ field: 1 })).toHaveProperty('issues')
})

it('serializes MCP arguments for admission and dispatch in baseline order', async () => {
  const { callSdkTool } = await import('../../packages/mcp-server/src/server/advanced-calls.ts')
  const { ToolRegistry, defineTool } = await import('@alvin0/ai-agent-sdk-core/tools')
  const tools = new ToolRegistry()
  tools.register(defineTool({ name: 'inspect', description: 'Inspect', parameters: { type: 'object' }, execute: args => args as { field: number } }))
  const reads: string[] = []
  const args = {
    get field() { reads.push('field'); return reads.length },
    toJSON() { reads.push('toJSON'); return { field: this.field } },
  }
  const reply = await callSdkTool({ name: 'local', version: '1', tools }, 'inspect', args,
    { mcpReq: { id: 1, signal: new AbortController().signal } } as never)
  expect(reads).toEqual(['toJSON', 'field', 'toJSON', 'field'])
  expect(reply.structuredContent).toEqual({ field: 4 })
})

it('reads live MCP limits in order on every prepared call', async () => {
  const { callSdkTool } = await import('../../packages/mcp-server/src/server/advanced-calls.ts')
  const { ToolRegistry, defineTool } = await import('@alvin0/ai-agent-sdk-core/tools')
  const tools = new ToolRegistry()
  tools.register(defineTool({ name: 'inspect', description: 'Inspect', parameters: { type: 'object' }, execute: () => ({ ok: true }) }))
  const reads: string[] = []
  let max = 1
  const options = {
    name: 'local', version: '1', tools,
    get maxInputBytes() { reads.push('input'); return max },
    get maxOutputBytes() { reads.push('output'); return 4096 },
  }
  const invoke = () => callSdkTool(options, 'inspect', { field: 1 },
    { mcpReq: { id: 1, signal: new AbortController().signal } } as never)
  expect((await invoke()).isError).toBe(true)
  max = 4096
  expect((await invoke()).structuredContent).toEqual({ ok: true })
  expect(reads).toEqual(['input', 'output', 'input', 'output'])
})

it('stops at the first invalid server limit and rejects oversized input before reading the catalog', async () => {
  const { callSdkTool } = await import('../../packages/mcp-server/src/server/advanced-calls.ts')
  const context = { mcpReq: { id: 1, signal: new AbortController().signal } } as never
  const reads: string[] = []
  let limit = -1
  const options = {
    name: 'local', version: '1',
    get maxInputBytes() { reads.push('limit'); return limit },
    get maxOutputBytes() { reads.push('output'); return 4096 },
    get tools(): never { throw new Error('catalog read too early') },
  }
  const input = { toJSON() { reads.push('encode'); return { text: 'é' } } }
  await expect(callSdkTool(options, 'inspect', input, context)).rejects.toThrow('maxInputBytes')
  expect(reads).toEqual(['limit'])
  limit = 12
  const reply = await callSdkTool(options, 'inspect', input, context)
  expect(reply.isError).toBe(true)
  expect(reads).toEqual(['limit', 'limit', 'output', 'encode'])
})
