import { expect, it, vi } from 'vitest'
import { embeddingDelivery } from '../../packages/core/src/composition/embedding/observation-capability.ts'
import { inactiveObservationPorts } from '../../packages/core/src/internal/rust-host/inactive-observation.ts'
import { toolHooks } from '../../packages/mcp-server/src/server/prepared-tool.ts'

type Hooks = Parameters<typeof toolHooks>[1]
type Request = Parameters<Hooks['dispatchToolCall']>[0]
const prepare = Symbol.for('@alvin0/ai-agent-sdk/prepare-single-tool')

it('keeps ordinary dispatch without a prepared entry', () => {
  const hooks = { dispatchToolCall: vi.fn() } as Hooks
  expect(toolHooks({}, hooks)).toBe(hooks)
})

it('prepares once per configuration, keeps the catalog live and forwards each invocation', async () => {
  const catalog = { revision: 0 }
  const invoke = vi.fn(async () => catalog.revision)
  const create = vi.fn(() => invoke)
  const hooks = { dispatchToolCall: Object.assign(vi.fn(), { [prepare]: create }) } as unknown as Hooks
  const owner = {}
  const initial = { catalog, call: {}, position: 1, signal: new AbortController().signal }
  const dispatch = (request: object) => toolHooks(owner, hooks).dispatchToolCall(request as Request)
  await expect(dispatch(initial)).resolves.toBe(0)
  catalog.revision++
  const next = { catalog, call: {}, position: 2, signal: new AbortController().signal }
  await expect(dispatch(next)).resolves.toBe(1)
  expect(create).toHaveBeenCalledExactlyOnceWith({ catalog })
  expect(invoke).toHaveBeenLastCalledWith(next.call, next.signal, next.position)
  const config: Record<string, unknown> = { ...next }
  for (const [key, value] of Object.entries({
    defaultTimeoutMs: 20, teardownTimeoutMs: 30, approvals: {}, interceptors: [], catalog: {},
  })) {
    config[key] = value
    await dispatch(config)
    await dispatch(config)
  }
  expect(create).toHaveBeenCalledTimes(6)
  await toolHooks({}, hooks).dispatchToolCall(config as unknown as Request)
  expect(create).toHaveBeenCalledTimes(7)
})

it('uses the server position only for fixed calls and refreshes the plan when limits change', async () => {
  const fixed = vi.fn(async () => 'server')
  const positioned = vi.fn(async () => 'positioned')
  const server = vi.fn(() => fixed)
  const hooks = toolHooks({}, {
    dispatchToolCall: Object.assign(vi.fn(), {
      [prepare]: () => positioned,
      [Symbol.for('@alvin0/ai-agent-sdk/prepare-server-tool')]: server,
    }),
  } as unknown as Hooks)
  const request = { catalog: {}, call: {}, signal: new AbortController().signal,
    position: { turn: 7, step: 3 } } as unknown as Request
  const limits = { operationTimeoutMs: 100, teardownTimeoutMs: 20 }
  const invoke = () => hooks.dispatchPrepared!(request.catalog, request.call, request.signal, limits, {}, 1, 1)
  await expect(invoke()).resolves.toBe('server')
  expect(fixed).toHaveBeenCalledExactlyOnceWith(request.call, request.signal)
  await expect(hooks.dispatchToolCall(request)).resolves.toBe('positioned')
  expect(positioned).toHaveBeenCalledExactlyOnceWith(request.call, request.signal, request.position)
  await invoke()
  expect(server).toHaveBeenCalledExactlyOnceWith({ catalog: request.catalog, defaultTimeoutMs: 100, teardownTimeoutMs: 20 })
  limits.operationTimeoutMs++
  await invoke()
  expect(server).toHaveBeenCalledTimes(2)
})

type Delivery = ReturnType<typeof embeddingDelivery>
type Port = Parameters<Delivery>[0]
type Event = Parameters<Delivery>[1]
const event = (data: object = {}, resource: object = {}) => ({ resource, data, correlation: {} }) as Event

it('falls back exactly once when a local event was not admitted', () => {
  const capture = vi.fn()
  const port = { capture } as unknown as Port
  inactiveObservationPorts.add(port)
  const local = vi.fn().mockReturnValueOnce(undefined).mockReturnValueOnce([{ accepted: false }])
  const deliver = embeddingDelivery(local)
  const start = event()
  const end = event({ status: 'success', reported: { total: 3 } })
  deliver(port, start, undefined)
  deliver(port, end, undefined)
  expect(local).toHaveBeenNthCalledWith(1, port, [start])
  expect(local).toHaveBeenNthCalledWith(2, port, [end])
  expect(capture).toHaveBeenCalledExactlyOnceWith(start)
})

it('keeps user contexts, custom ports, errors and serialization hooks on ordinary delivery', () => {
  const capture = vi.fn()
  const port = { capture } as unknown as Port
  const local = vi.fn()
  const deliver = embeddingDelivery(local)
  deliver(port, event(), undefined)
  inactiveObservationPorts.add(port)
  deliver(port, event(), {})
  const read = vi.fn()
  for (const value of [
    event({ status: 'error' }), event({ error: null }), event({}, { attributes: {} }),
    event({ toJSON: read }), event({ reported: Object.defineProperty({}, 'value', { get: read }) }),
    event({ get status() { return read() } }), event({ user: {} }),
  ]) deliver(port, value, undefined)
  expect(capture).toHaveBeenCalledTimes(9)
  expect(read).not.toHaveBeenCalled()
  expect(local).not.toHaveBeenCalled()
})
