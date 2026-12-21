import { ToolCallId, isJsonValue } from '@alvin0/ai-agent-sdk-core'
import type { ServerContext, CallToolResult } from '@modelcontextprotocol/server'
import type { SdkMcpServerOptions } from './advanced-types.ts'
import { MCP_SERVER_DEFAULTS, MCP_TOOL_CALL } from '../common/config.ts'
import { requireMcpServerBridge, serverGlue } from '../common/rust.ts'
import type { dispatchToolCall } from '@alvin0/ai-agent-sdk-core/tools'

type Dispatch = typeof dispatchToolCall
type Request = Parameters<Dispatch>[0]
type Setup = Pick<Request, 'catalog' | 'defaultTimeoutMs' | 'teardownTimeoutMs' | 'approvals' | 'interceptors'>
type Prepared = (call: Request['call'], signal: Request['signal'], position: Request['position']) => ReturnType<Dispatch>
type Prepare = (options: Setup) => Prepared
type ServerInvoke = (call: Request['call'], signal: Request['signal']) => ReturnType<Dispatch>
const prepareServer = Symbol.for('@alvin0/ai-agent-sdk/prepare-server-tool')
const prepareSingle = Symbol.for('@alvin0/ai-agent-sdk/prepare-single-tool')

// An owner is one server configuration, never the global dispatch function.
// Retain neither a call, its position nor a cancellation signal. The catalog
// is a live reference. Core owns policy delegation and catalog lookups.
type Hooks = {
  dispatchToolCall: Dispatch
  dispatchPrepared?: (catalog: Setup['catalog'], call: Request['call'], signal: Request['signal'],
    limits: { operationTimeoutMs: number; teardownTimeoutMs: number },
    options: Pick<Setup, 'approvals' | 'interceptors'>, turn: number, step: number) => ReturnType<Dispatch>
}
const servers = new WeakMap<object, Hooks>()

export function toolHooks(owner: object, hooks: Hooks): Hooks {
  const previous = servers.get(owner)
  if (previous) return previous
  const dispatch = hooks.dispatchToolCall
  const prepare = Reflect.get(dispatch, prepareSingle) as Prepare | undefined
  if (typeof prepare !== 'function') return hooks
  const server = Reflect.get(dispatch, prepareServer) as ((options: Setup) => ServerInvoke) | undefined
  // Keep the two plans independent. A positioned dispatch (e.g. from the
  // logging path) must never silently substitute the server position.
  function cache<T>(create: (options: Setup) => T) {
    let current: { setup: Setup; invoke: T } | undefined
    return (catalog: Setup['catalog'], defaultTimeoutMs: Setup['defaultTimeoutMs'],
      teardownTimeoutMs: Setup['teardownTimeoutMs'], approvals: Setup['approvals'], interceptors: Setup['interceptors']) => {
      const setup = current?.setup
      if (current && setup && setup.catalog === catalog && setup.defaultTimeoutMs === defaultTimeoutMs &&
        setup.teardownTimeoutMs === teardownTimeoutMs && setup.approvals === approvals && setup.interceptors === interceptors)
        return current.invoke
      const next = { catalog, ...(defaultTimeoutMs !== undefined && { defaultTimeoutMs }),
        ...(teardownTimeoutMs !== undefined && { teardownTimeoutMs }), ...(approvals !== undefined && { approvals }),
        ...(interceptors !== undefined && { interceptors }) }
      current = { setup: next, invoke: create.call(dispatch, next) }
      return current.invoke
    }
  }
  const prepared = cache(prepare)
  const fixed = typeof server === 'function' ? cache(server) : undefined
  const bound = {
    ...hooks,
    dispatchToolCall(request: Request) {
      const { catalog, defaultTimeoutMs, teardownTimeoutMs, approvals, interceptors } = request
      return prepared(catalog, defaultTimeoutMs, teardownTimeoutMs, approvals, interceptors)(
        request.call, request.signal, request.position)
    },
    dispatchPrepared(catalog: Setup['catalog'], call: Request['call'], signal: Request['signal'],
      limits: { operationTimeoutMs: number; teardownTimeoutMs: number },
      options: Pick<Setup, 'approvals' | 'interceptors'>, turn: number, step: number) {
      const { operationTimeoutMs, teardownTimeoutMs } = limits
      const approvals = options.approvals === undefined ? undefined : options.approvals
      const interceptors = options.interceptors === undefined ? undefined : options.interceptors
      if (fixed) return fixed(catalog, operationTimeoutMs, teardownTimeoutMs, approvals, interceptors)(call, signal)
      return prepared(catalog, operationTimeoutMs, teardownTimeoutMs, approvals, interceptors)(call, signal, { turn, step })
    },
  }
  servers.set(owner, bound)
  return bound
}

function readResult(result: Awaited<ReturnType<Dispatch>>, mask: number, describe?: (block: unknown) => number) {
  const content = Array.from(result.content)
  const extra = result.additionalContext
  if (extra != null) content.push(...Array.from(extra))
  const blocks = content.map(block => {
    const retain = describe && mask !== undefined ? (describe(block) & mask) === 0 : isJsonValue(block)
    return retain ? block : { type: block.type }
  })
  const isError = result.isError
  return result.isError ? { content: blocks, isError, error: result.error } :
    { content: blocks, isError, value: result.value }
}

const limitKeys = Object.keys(MCP_SERVER_DEFAULTS) as (keyof typeof MCP_SERVER_DEFAULTS)[]
function limitsFor(options: SdkMcpServerOptions, hooks: Hooks) {
  for (const key of limitKeys) {
    const value = options[key]
    if (value != null) return serverGlue<typeof MCP_SERVER_DEFAULTS>('mcpToolLimits', [options, key, value], hooks)
  }
  return MCP_SERVER_DEFAULTS
}

// One host suspension spans the prepared tool invocation. The input size
// check and rawArguments deliberately observe two separate serializations.
export async function toolEffect(operation: string,
  args: [SdkMcpServerOptions, string, Record<string, unknown>, ServerContext],
  hooks: ReturnType<typeof toolHooks>): Promise<CallToolResult> {
  const [options, toolName, input, context] = args
  if (!hooks.dispatchPrepared || 'logger' in options || 'onError' in options)
    return serverGlue(operation, args, hooks)
  const limits = limitsFor(options, hooks)
  void options.integrationFamily
  const { frame, project, jsonDescriptorFacts } = requireMcpServerBridge()
  const admit = (value: unknown, limit: number, output: boolean): number | CallToolResult => {
    const packet = JSON.stringify(value)
    if (packet === undefined) throw new TypeError('MCP server value is not JSON serializable')
    return JSON.parse(frame(packet, limit, output))
  }
  const inputFrame = admit(input, limits.maxInputBytes, false)
  if (typeof inputFrame !== 'number') return inputFrame
  const catalog = options.tools
  if (catalog === undefined) return serverGlue('mcpToolMissing', [toolName], hooks)
  try {
    const parent = context.mcpReq.signal
    if (limits.operationTimeoutMs > MCP_TOOL_CALL.maxDelay)
      throw new RangeError('MCP server operation timeout exceeds the unsigned 32-bit limit')
    const controller = new AbortController()
    const signal = AbortSignal.any([parent, controller.signal])
    const timer = setTimeout(() =>
      controller.abort(new DOMException('The operation was aborted due to timeout', 'TimeoutError')), limits.operationTimeoutMs)
    timer.unref?.()
    const dispose = () => clearTimeout(timer)
    signal.addEventListener('abort', dispose, { once: true })
    let result: Awaited<ReturnType<Dispatch>>
    try {
      signal.throwIfAborted()
      const call = { callId: ToolCallId(MCP_TOOL_CALL.prefix + String(context.mcpReq.id)), toolName, rawArguments: JSON.stringify(input) }
      result = await hooks.dispatchPrepared(catalog, call, signal, limits, options, MCP_TOOL_CALL.turn, MCP_TOOL_CALL.step)
    } finally {
      dispose()
      signal.removeEventListener('abort', dispose)
    }
    const mask = admit(result, limits.maxOutputBytes, true)
    if (typeof mask !== 'number') return mask
    return JSON.parse(project(JSON.stringify(readResult(result, mask, jsonDescriptorFacts)))) as CallToolResult
  } catch (error) {
    return serverGlue('mcpToolFailed', [options, error], hooks)
  }
}
