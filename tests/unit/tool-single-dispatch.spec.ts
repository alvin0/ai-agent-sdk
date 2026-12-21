import { expect, it, vi } from 'vitest'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { ToolCallId } from '../../packages/core/src/primitives/brand.ts'
import { defineTool, type ToolDefinition, type ToolExecutionResult } from '../../packages/core/src/agent/tool/definition.ts'
import { dispatchToolCall, type DispatchToolCallOptions, type ToolCallRequest } from '../../packages/core/src/agent/tool/pipeline-contract.ts'
import { ToolError } from '../../packages/core/src/agent/tool/errors.ts'

const key = Symbol.for('@alvin0/ai-agent-sdk/prepare-single-tool')
const call = { callId: ToolCallId('single'), toolName: 'read', rawArguments: '{"n":7}' }
const position = { turn: 1, step: 1 }
type Config = Omit<DispatchToolCallOptions, 'signal' | 'call' | 'position'>
type Prepare = { [key](config: Config): (call: ToolCallRequest, signal: AbortSignal, p: typeof position) => Promise<ToolExecutionResult> }
function fixture(execute: ToolDefinition['execute'], options: Partial<Config> = {}) {
  const catalog = new ToolRegistry()
  catalog.register(defineTool({ name: 'read', description: 'read data', parameters: {}, execute }))
  const config = { catalog, defaultTimeoutMs: 3000, teardownTimeoutMs: 100, ...options }
  const invoke = (dispatchToolCall as unknown as Prepare)[key](config)
  const { signal } = new AbortController()
  return { invoke: () => invoke(call, signal, position), ordinary: () => dispatchToolCall({ ...config, signal, call, position }) }
}

it('uses one terminal receipt per prepared call and preserves output identity', async () => {
  const value = { x: 5 }
  const signals: AbortSignal[] = []
  const dispatch = fixture((args, ctx) => {
    signals.push(ctx.signal)
    expect(args).toEqual({ n: 7 })
    ctx.addContext('context')
    ctx.concludeTurn()
    return value
  })
  const expected = await dispatch.ordinary()
  const runtime = requireRustRuntime() as unknown as { preparedToolDispatch(packet: string): string }
  const spy = vi.spyOn(runtime, 'preparedToolDispatch')
  try {
    for (let i = 0; i < 5; i++) {
      const actual = await dispatch.invoke()
      expect(actual).toStrictEqual(expected)
      expect(!actual.isError && actual.value).toBe(value)
    }
    expect(spy).toHaveBeenCalledTimes(5)
    expect(signals.map(signal => signal.aborted)).toEqual(Array(6).fill(false))
  } finally { spy.mockRestore() }
})

it('preserves denial before execution and rethrows fatal errors by identity', async () => {
  const body = vi.fn(() => 'unsafe')
  const guarded = fixture(body, { interceptors: [{ name: 'guard', async before() { return { kind: 'deny', reason: 'blocked' } } }] })
  expect(await guarded.invoke()).toStrictEqual(await guarded.ordinary())
  expect(body).not.toHaveBeenCalled()
  const fatal = ToolError.fatal('fatal')
  await expect(fixture(() => { throw fatal }).invoke()).rejects.toBe(fatal)
})

it('preserves errors and timeouts', async () => {
  const failed = fixture(async () => { throw new Error('bad') })
  expect(await failed.invoke()).toStrictEqual(await failed.ordinary())
  const timed = fixture((_, ctx) => new Promise(resolve => {
    ctx.signal.addEventListener('abort', () => resolve('late'), { once: true })
  }), { defaultTimeoutMs: 15 })
  expect(await timed.invoke()).toStrictEqual(await timed.ordinary())
})

const serverKey = Symbol.for('@alvin0/ai-agent-sdk/prepare-server-tool')
type Server = { [serverKey](config: Config): (call: ToolCallRequest, signal: AbortSignal) => Promise<ToolExecutionResult> }
const prepareServer = (dispatchToolCall as unknown as Server)[serverKey]

it('plans once for a server, with just one receipt per call including live catalog replacement', async () => {
  const catalog = new ToolRegistry()
  const register = (n: number) => catalog.register(defineTool({
    name: 'read', description: 'read', parameters: {}, execute(_, ctx) {
      expect([ctx.turn, ctx.step, ctx.callId]).toEqual([1, 1, call.callId])
      return n
    },
  }))
  const dispose = register(1)
  const invoke = prepareServer({ catalog, defaultTimeoutMs: 1000, teardownTimeoutMs: 100 })
  const runtime = requireRustRuntime() as unknown as Record<'agentJsBridge' | 'toolTimer' | 'toolCallback' |
    'preparedToolDispatch', (...args: unknown[]) => unknown>
  const bridges = (['agentJsBridge', 'toolTimer', 'toolCallback', 'preparedToolDispatch'] as const)
    .map(name => vi.spyOn(runtime, name))
  try {
    for (let i = 0; i < 40; i++) {
      const result = await invoke(call, new AbortController().signal)
      expect(result.isError).toBe(false)
      if (!result.isError) expect(result.value).toBe(1)
    }
    expect(bridges.map(spy => spy.mock.calls.length)).toEqual([0, 0, 0, 40])
  } finally { for (const spy of bridges) spy.mockRestore() }
  dispose()
  register(2)
  expect(await invoke(call, new AbortController().signal)).toMatchObject({ value: 2 })
})

it('does not bypass interception, approval or a pre-aborted parent on a server', async () => {
  const catalog = new ToolRegistry()
  const execute = vi.fn(() => 'blocked')
  catalog.register(defineTool({ name: 'read', description: 'guarded', parameters: {}, execute }))
  const controller = new AbortController()
  const order: string[] = []
  const config: Config = { catalog, interceptors: [{ name: 'guard', async before() {
    order.push('before')
    return { kind: 'ask' }
  } }] }
  const compare = async (config: Config) => {
    const signal = controller.signal
    const ordinary = dispatchToolCall({ ...config, call, signal, position })
    const prepared = prepareServer(config)(call, signal)
    const [a,b] = await Promise.allSettled([ordinary, prepared])
    expect(b).toStrictEqual(a)
  }
  await compare(config)
  expect(order).toEqual(['before','before'])
  controller.abort(new Error('cancelled'))
  await compare({catalog})
  expect(execute).not.toHaveBeenCalled()
})
