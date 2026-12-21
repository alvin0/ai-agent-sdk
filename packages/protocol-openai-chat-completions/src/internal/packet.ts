import { render, restore } from './slot-output.ts'
import { readHistory } from './history-reads.ts'
import { ModelAdapter, type ToolSchema } from '@alvin0/ai-agent-sdk-core'
import type { WireRuntime } from './rust-runtime.ts'
import type { ProtocolRequest } from '../contract.ts'
import type { ChatCompletionsDialect, WireRequest } from '../wire.ts'
import { modelError, type WireError } from './json.ts'

function record(value: unknown): value is object {
  return !!value && typeof value === 'object'
}

type Project = NonNullable<WireRuntime['chatSlots']>
interface Frame {
  project: Project
  header: string
  settings: string
  flag: string
  prefix: string
  suffix: string
}
// Retain one projected frame per live configuration and representation.
// Neither input messages nor materialized caller objects are retained.
const objects = new WeakMap<object, Frame>()
const bodies = new WeakMap<object, Frame>()

const history = Symbol.for('@alvin0/ai-agent-sdk/read-encoded-run-history')

export function slotPacket(request: ProtocolRequest, dialect: ChatCompletionsDialect,
  runtime: WireRuntime, body: true): string | undefined
export function slotPacket(request: ProtocolRequest, dialect: ChatCompletionsDialect,
  runtime: WireRuntime, body: false): WireRequest | undefined
export function slotPacket(request: ProtocolRequest, dialect: ChatCompletionsDialect,
  runtime: WireRuntime, body: boolean): WireRequest | string | undefined {
  const project = runtime.chatSlots
  if (!project || !record(request)) return
  const options = request.options
  if (!record(options)) return
  const messages = request.options.messages
  if (!Array.isArray(messages)) return
  const { count, expand, tags, values, system, systemRole, replay: reasoningReplay } = readHistory(request, options, messages, dialect)
  const complete = tags.length === count && count > 0
  // The engine has already materialized the immutable messages. Borrow
  // text slots directly. Keep its encoded history for the general fallback.
  if (!complete && body && Object.isFrozen(messages)) {
    const read = Object.getOwnPropertyDescriptor(ModelAdapter, history)?.value as
      ((entries: readonly unknown[]) => string | undefined) | undefined
    if (read?.(messages) !== undefined) return
  }
  // Capture only fields used by the baseline. A presence test and its
  // subsequent read can see different user getter values. In particular,
  // unrelated extensions and disabled generation controls are opaque.
  const outputFormat = options.outputFormat
  const structuredOutputs = dialect.structuredOutputs
  const model = options.model
  const generation = request.options
  const streamUsage = dialect.streamUsage
  const cap = dialect.maxTokensField
  const maxTokensField = cap === false || request.maxTokens === undefined ? false : dialect.maxTokensField
  const maxTokens = maxTokensField === false ? undefined : request.maxTokens
  const sampling = request.options
  const temperature = dialect.sampling && sampling.temperature !== undefined ? sampling.temperature : undefined
  const topP = dialect.sampling && sampling.topP !== undefined ? sampling.topP : undefined
  const stop = dialect.stop && generation.stop !== undefined && generation.stop.length ? [...generation.stop] : undefined
  const reasoningFormat = dialect.reasoningFormat
  const reasoningEffort = generation.reasoningEffort
  const catalog = request.options
  const tools = dialect.tools && catalog.tools !== undefined && catalog.tools.length ? catalog.tools : undefined
  const owner = tools ?? options
  // Borrow function fields for eager object output. The caller keeps nested
  // identities and the top-level parameters copy is made only once.
  let borrowed: ToolSchema[] | undefined
  let projected = tools
  if (tools) {
    const functions: NonNullable<typeof borrowed> = []
    for (const tool of tools) {
      if ('type' in tool && tool.type === 'native') {
        projected = [{ type: 'native', name: tool.name } as typeof tool]
        break
      }
      const { name, description, parameters } = tool as ToolSchema
      functions.push({ name, description, parameters: { ...parameters } })
    }
    if (body && functions.length === tools.length) projected = functions
    else if (functions.length === tools.length) {
      borrowed = functions
      projected = [{ name: '', description: '', parameters: {} }]
    }
  }
  const toolChoice = tools && catalog.toolChoice !== undefined ? catalog.toolChoice : undefined
  const parallelToolCalls = tools && dialect.parallelToolCalls
  const promptCacheKey = dialect.promptCacheKey === undefined ? undefined : dialect.promptCacheKey
  const metadata = { model, messages: complete ? [] : expand(), system, tools: projected,
    outputFormat, temperature, topP, stop, reasoningEffort, toolChoice }
  const header = JSON.stringify({ options: metadata, maxTokens })
  const settings = JSON.stringify({ systemRole, reasoningReplay, structuredOutputs, streamUsage,
    maxTokensField, sampling: temperature !== undefined || topP !== undefined, stop: stop !== undefined,
    reasoningFormat, tools: tools !== undefined, parallelToolCalls, promptCacheKey })
  function attach(result: WireRequest) {
    const shape = result.tools?.[0]
    if (borrowed && shape?.type === 'function')
      result.tools = borrowed.map(fn => ({ type: shape.type, function: fn }))
    return result
  }
  if (!complete) {
    const full = runtime.chatSerialize(header, settings)
    if (full.startsWith('!')) throw modelError(JSON.parse(full.slice(1)) as WireError)
    return body ? full : attach(JSON.parse(full) as WireRequest)
  }
  const cache = body ? bodies : objects
  let frame = cache.get(owner)
  if (frame?.header !== header || frame.settings !== settings || frame.project !== project) frame = undefined
  let packet = project(frame ? '' : header, frame?.flag ?? settings, tags, Number(body))
  if (packet.startsWith('!')) throw modelError(JSON.parse(packet.slice(1)) as WireError)
  if (packet) {
    if (!frame) {
      // The first byte is an opaque replay selector. There is one operation
      // per input shape. The remaining data is already in provider key order.
      const end = 1 + tags.length
      const boundary = body ? packet.indexOf('\n', end) : packet.length
      frame = { header, settings, project, flag: packet[0]!, prefix: packet.slice(end, boundary),
        suffix: body ? packet.slice(boundary + 1) : '' }
      packet = packet.slice(1, end)
      cache.set(owner, frame)
    }
    return body ? render(packet, frame, values) : attach(restore(packet, frame, values))
  }
  // Active reasoning needs the complete provider state. Reuse the already
  // captured metadata so that option and schema getters run only once.
  const replay = JSON.parse(header) as { options: { messages: unknown[] } }
  replay.options.messages = expand()
  const full = runtime.chatSerialize(JSON.stringify(replay), settings)
  if (full.startsWith('!')) throw modelError(JSON.parse(full.slice(1)) as WireError)
  return body ? full : attach(JSON.parse(full) as WireRequest)
}
