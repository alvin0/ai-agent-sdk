import { captureImage } from './internal/media.ts'
import type { ContentBlock, Message } from '@alvin0/ai-agent-sdk-core'
import type { ProtocolRequest } from './contract.ts'
import type { ChatCompletionsDialect } from './wire.ts'

// These are host reads, including repeated reads that can run application
// accessors. Never stringify a caller's message, its source or a content block.
// The returned records contain only fields for the Rust codec.
function texts(blocks: readonly ContentBlock[]) {
  return blocks.filter(block => block.type === 'text').map(block => ({ type: 'text', text: block.text }))
}

type Replay = ChatCompletionsDialect['reasoningReplay']
const keepsField = (state: { field?: string }) => state.field === 'reasoning_content' || state.field === 'reasoning'
  || state.field === 'think-tag'

function mediaFields(block: ContentBlock, type: 'text' | 'image' | 'document') {
  if (block.type === 'text') {
    const text = block.text
    return typeof text === 'string' ? text : { type: 'text', text }
  }
  return block.type === 'image' ? captureImage(block, type) : { type }
}

function reasoningFields(block: Extract<ContentBlock, { type: 'reasoning' }>, replay: Replay, model: string) {
  const type = 'reasoning'
  if (replay === false) return { type }
  if (replay !== 'auto') return { type, text: block.text.length ? block.text : '' }
  const state = block.providerState as { protocol?: string; model?: string; field?: string } | undefined
  if (state?.protocol !== 'openai-chat-completions' || state.model !== model) return { type }
  if (!keepsField(state)) return { type }
  const providerState = { protocol: 'openai-chat-completions', model, field: state.field }
  return { type, providerState, text: block.text.length ? block.text : '' }
}

function blockFields(block: ContentBlock, replay: Replay, model: string) {
  const type = block.type
  switch (type) {
    case 'text':
    case 'image':
    case 'document':
      return mediaFields(block, type)
    case 'tool-call':
      return { type, id: block.id, name: block.name, arguments: block.arguments.length ? block.arguments : '' }
    case 'tool-result':
      return { type, toolCallId: block.toolCallId, content: texts(block.content) }
    case 'reasoning':
      return reasoningFields(block, replay, model)
    default: return { type }
  }
}

type Field = ReturnType<typeof blockFields>
type Content = Exclude<Field, string>[]
interface Slots { rows: (object | string)[]; tags: string; values: string[] }

/** The fields of a message. A single one needs no temporary array. */
function readBlocks(message: Message, replay: Replay, model: string): Field | Field[] | undefined {
  let head: Field | undefined
  let rest: Field[] | undefined
  for (const block of message.content) {
    const field = blockFields(block, replay, model)
    if (head === undefined) head = field
    else (rest ??= [head]).push(field)
  }
  return rest ?? head
}

function expandFields(fields: Field | Field[] | undefined): Content {
  if (fields === undefined) return []
  const list = Array.isArray(fields) ? fields : [fields]
  return list.map(field => typeof field === 'string' ? { type: 'text', text: field } : field) as Content
}

/** Index of the first message after the last user turn. Older sources are opaque. */
function activeStart(turns: readonly Message[]): number {
  for (let i = turns.length - 1; i >= 0; i--) {
    const message = turns[i]
    if (message?.role !== 'user') continue
    if (message.source?.kind === 'app' || message.source?.kind === 'tool') continue
    if (message.content.some(block => block.type !== 'tool-result')) return i + 1
  }
  return 0
}

/** A complete single text is one slot, without a second copy of its message. */
function addText({ rows, values }: Slots, role: string, text: Field | Field[] | undefined): text is string {
  if (typeof text !== 'string' || !text.length || (role !== 'user' && role !== 'assistant')) return false
  values.push(text)
  rows.push(text)
  return true
}

const isText = (value: unknown): value is string => typeof value === 'string'

/** The only call of a message. One reasoning block may come before it. */
function onlyCall(content: Content) {
  if (content.length === 1) return content[0]
  return content.length === 2 && content[0]?.type === 'reasoning' ? content[1] : undefined
}

function addCall(slots: Slots, content: Content): void {
  const call = onlyCall(content)
  if (call?.type !== 'tool-call' || !('id' in call)) return
  if (!isText(call.id) || !isText(call.name) || !isText(call.arguments) || !call.arguments.length) return
  slots.values.push(call.id, call.name, call.arguments)
  slots.tags += content.length === 2 ? '\x05' : '\x04'
}

function addResult(slots: Slots, content: Content): void {
  const first = content[0]
  if (content.length !== 1 || first?.type !== 'tool-result' || !('toolCallId' in first)) return
  const text = first.content.length === 1 ? first.content[0]?.text : undefined
  if (!isText(first.toolCallId) || !isText(text)) return
  slots.values.push(first.toolCallId, text)
  slots.tags += '\x06'
}

function addSlot(slots: Slots, role: string, content: Content): void {
  if (role === 'assistant') addCall(slots, content)
  else if (role === 'user') addResult(slots, content)
}

const keepsReplay = (message: Message, replay: Replay) => replay !== 'auto'
  || (message.source?.kind === 'model' && message.source.replayState !== undefined)

/** Only the two source facts used by the codec cross this boundary. */
const modelSource = { kind: 'model', replayState: null }
function sourceFact(role: string, recent: boolean, replayable: boolean) {
  if (role === 'user' && recent) return { kind: 'app' }
  return replayable ? modelSource : undefined
}

function textTag(role: string, recent: boolean): string {
  if (role === 'assistant') return '\x03'
  return recent ? '\x02' : '\x01'
}

export function readHistory(request: ProtocolRequest, options: ProtocolRequest['options'], messages: readonly Message[],
  dialect: ChatCompletionsDialect) {
  const slots: Slots = { rows: [], tags: '', values: [] }
  const { rows, values } = slots
  const systems = messages.filter(message => message.role === 'system')
  for (const message of systems) rows.push({ role: 'system', content: texts(message.content) })
  const system = request.options.system === undefined ? undefined : request.options.system
  const systemRole = system || systems.length ? dialect.systemRole : undefined
  const replay = dialect.reasoningReplay === false ? false : dialect.reasoningReplay ?? 'auto'
  const model = replay === false ? '' : options.model
  const start = activeStart(options.messages)
  options.messages.forEach((message, index) => {
    if (message.role === 'system') return
    const recent = index >= start
    const active = message.role === 'assistant' && recent && replay !== false
    const replayable = active && keepsReplay(message, replay)
    const role = message.role
    const fields = readBlocks(message, replayable ? replay : false, model)
    const aligned = slots.tags.length === rows.length
    if (aligned && addText(slots, role, fields)) { slots.tags += textTag(role, recent); return }
    const content = expandFields(fields)
    if (aligned) addSlot(slots, role, content)
    rows.push({ role, content, source: sourceFact(role, recent, replayable) })
  })
  const { tags } = slots
  // Only mixed histories and active replay need the general codec. Expand
  // earlier text slots from their already observed data without re-reading.
  function expand() {
    return rows.map((row, i) => typeof row === 'string' ? {
      role: tags[i] === '\x03' ? 'assistant' : 'user', content: [{ type: 'text', text: row }],
      source: tags[i] === '\x02' ? { kind: 'app' } : undefined,
    } : row)
  }
  return { system, systemRole, replay, count: rows.length, expand, tags, values }
}
