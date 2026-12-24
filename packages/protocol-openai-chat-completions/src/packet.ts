import { render, restore } from './slot-output.ts'
import { readHistory } from './history-reads.ts'
import { ModelAdapter, type Message, type ToolSchema } from '@alvin0/ai-agent-sdk-core'
import type { WireRuntime } from './internal/rust-runtime.ts'
import type { ProtocolRequest } from './contract.ts'
import type { ChatCompletionsDialect, WireRequest } from './wire.ts'
import { modelError, type WireError } from './internal/json.ts'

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
  const input = readInput(request, runtime)
  if (!input) return
  const { project, options, messages } = input
  const slots = readHistory(request, options, messages, dialect)
  const complete = isComplete(slots)
  if (!complete && body && encodedByEngine(messages)) return
  const captured = captureRequest({ request, options, dialect, body }, slots, complete)
  if (!complete) return serialized(runtime, captured, body)
  const [packet, frame] = projectSlots(captured, { ...slots, project, body })
  if (!frame) return serialized(runtime, { ...captured, header: expandHeader(captured.header, slots.expand()) }, body)
  return body ? render(packet, frame, slots.values) : attach(restore(packet, frame, slots.values), captured.borrowed)
}

const isComplete = ({ tags, count }: { tags: string; count: number }) => tags.length === count && count > 0

function readInput(request: ProtocolRequest, runtime: WireRuntime) {
  const project = runtime.chatSlots
  if (!project || !record(request)) return
  const options = request.options
  if (!record(options)) return
  const messages = request.options.messages
  return Array.isArray(messages) ? { project, options, messages: messages as readonly Message[] } : undefined
}

function serialized(runtime: WireRuntime, { header, settings, borrowed }: Captured, body: boolean) {
  const full = accepted(runtime.chatSerialize(header, settings))
  return body ? full : attach(JSON.parse(full) as WireRequest, borrowed)
}

/** Active reasoning needs the complete provider state. Reuse the already
 * captured metadata so that option and schema getters run only once. */
function expandHeader(header: string, messages: unknown[]): string {
  const replay = JSON.parse(header) as { options: { messages: unknown[] } }
  replay.options.messages = messages
  return JSON.stringify(replay)
}

/** Project the slots with the frame of an equal request, or with a new one. */
function projectSlots({ header, settings, owner }: Captured,
  { tags, project, body }: { tags: string; project: Project; body: boolean }): [string, Frame?] {
  const cache = body ? bodies : objects
  const known = cache.get(owner)
  if (known?.header === header && known.settings === settings && known.project === project) {
    const packet = accepted(project('', known.flag, tags, Number(body)))
    return packet ? [packet, known] : [packet]
  }
  const packet = accepted(project(header, settings, tags, Number(body)))
  if (!packet) return [packet]
  const frame = openFrame(packet, tags.length, body, { header, settings, project })
  cache.set(owner, frame)
  return [packet.slice(1, 1 + tags.length), frame]
}

type Captured = ReturnType<typeof captureRequest>

function accepted(packet: string): string {
  if (packet.startsWith('!')) throw modelError(JSON.parse(packet.slice(1)) as WireError)
  return packet
}

/** The engine has already materialized the immutable messages. Borrow text
 * slots directly. Keep its encoded history for the general fallback. */
function encodedByEngine(messages: readonly unknown[]): boolean {
  if (!Object.isFrozen(messages)) return false
  const read = Object.getOwnPropertyDescriptor(ModelAdapter, history)?.value as
    ((entries: readonly unknown[]) => string | undefined) | undefined
  return read?.(messages) !== undefined
}

/** The first byte of a packet is an opaque replay selector. There is one operation
 * per input shape. The remaining data is already in provider key order. */
function openFrame(packet: string, shapes: number, body: boolean,
  key: Pick<Frame, 'header' | 'settings' | 'project'>): Frame {
  const end = 1 + shapes
  const boundary = body ? packet.indexOf('\n', end) : packet.length
  const suffix = body ? packet.slice(boundary + 1) : ''
  return { ...key, flag: packet[0]!, prefix: packet.slice(end, boundary), suffix }
}

function attach(result: WireRequest, borrowed: ToolSchema[] | undefined): WireRequest {
  const shape = result.tools?.[0]
  if (borrowed && shape?.type === 'function') result.tools = borrowed.map(fn => ({ type: shape.type, function: fn }))
  return result
}

type Options = ProtocolRequest['options']

function captureLimit(request: ProtocolRequest, dialect: ChatCompletionsDialect) {
  const cap = dialect.maxTokensField
  const maxTokensField = cap === false || request.maxTokens === undefined ? false : dialect.maxTokensField
  return { maxTokensField, maxTokens: maxTokensField === false ? undefined : request.maxTokens }
}

function captureSampling(sampling: Options, dialect: ChatCompletionsDialect) {
  const temperature = dialect.sampling && sampling.temperature !== undefined ? sampling.temperature : undefined
  const topP = dialect.sampling && sampling.topP !== undefined ? sampling.topP : undefined
  return { temperature, topP }
}

const captureStop = (generation: Options, dialect: ChatCompletionsDialect) =>
  dialect.stop && generation.stop !== undefined && generation.stop.length ? [...generation.stop] : undefined

const offeredTools = (catalog: Options, dialect: ChatCompletionsDialect) =>
  dialect.tools && catalog.tools !== undefined && catalog.tools.length ? catalog.tools : undefined

type Offered = { projected: Options['tools']; borrowed?: ToolSchema[] }

/** Borrow function fields for eager object output. The caller keeps nested
 * identities and the top-level parameters copy is made only once. */
function captureTools(tools: Options['tools'], body: boolean): Offered {
  if (!tools) return { projected: tools }
  const functions: ToolSchema[] = []
  let projected = tools
  for (const tool of tools) {
    if ('type' in tool && tool.type === 'native') {
      projected = [{ type: 'native', name: tool.name } as typeof tool]
      break
    }
    const { name, description, parameters } = tool as ToolSchema
    functions.push({ name, description, parameters: { ...parameters } })
  }
  if (functions.length !== tools.length) return { projected }
  if (body) return { projected: functions }
  return { projected: [{ name: '', description: '', parameters: {} }], borrowed: functions }
}

// Capture only fields used by the baseline. A presence test and its
// subsequent read can see different user getter values. In particular,
// unrelated extensions and disabled generation controls are opaque.
function captureRequest(
  source: { request: ProtocolRequest; options: Options; dialect: ChatCompletionsDialect; body: boolean },
  { system, systemRole, replay: reasoningReplay, expand }: ReturnType<typeof readHistory>, complete: boolean,
) {
  const { request, options, dialect } = source
  const outputFormat = options.outputFormat
  const structuredOutputs = dialect.structuredOutputs
  const model = options.model
  const generation = request.options
  const streamUsage = dialect.streamUsage
  const { maxTokensField, maxTokens } = captureLimit(request, dialect)
  const { temperature, topP } = captureSampling(request.options, dialect)
  const stop = captureStop(generation, dialect)
  const reasoningFormat = dialect.reasoningFormat
  const reasoningEffort = generation.reasoningEffort
  const catalog = request.options
  const tools = offeredTools(catalog, dialect)
  const { projected, borrowed } = captureTools(tools, source.body)
  const toolChoice = tools && catalog.toolChoice !== undefined ? catalog.toolChoice : undefined
  const parallelToolCalls = tools && dialect.parallelToolCalls
  const promptCacheKey = dialect.promptCacheKey === undefined ? undefined : dialect.promptCacheKey
  const metadata = { model, messages: complete ? [] : expand(), system, tools: projected,
    outputFormat, temperature, topP, stop, reasoningEffort, toolChoice }
  const header = JSON.stringify({ options: metadata, maxTokens })
  const settings = JSON.stringify({ systemRole, reasoningReplay, structuredOutputs, streamUsage,
    maxTokensField, sampling: temperature !== undefined || topP !== undefined, stop: stop !== undefined,
    reasoningFormat, tools: tools !== undefined, parallelToolCalls, promptCacheKey })
  return { header, settings, borrowed, owner: tools ?? options }
}
