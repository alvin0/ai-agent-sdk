import { captureImage } from './media.ts'
import type { ContentBlock, Message } from '@alvin0/ai-agent-sdk-core'
import type { ProtocolRequest } from '../contract.ts'
import type { ChatCompletionsDialect } from '../wire.ts'

// These are host reads, including repeated reads that can run application
// accessors. Never stringify a caller's message, its source or a content block.
// The returned records contain only fields for the Rust codec.
function texts(blocks: readonly ContentBlock[]) {
  return blocks.filter(block => block.type === 'text').map(block => ({ type: 'text', text: block.text }))
}

function blockFields(block: ContentBlock, replay: ChatCompletionsDialect['reasoningReplay'], model: string) {
  const type = block.type
  switch (type) {
    case 'text':
    case 'image':
    case 'document':
      if (block.type === 'text') {
        const text = block.text
        return typeof text === 'string' ? text : { type: 'text', text }
      }
      if (block.type === 'image') return captureImage(block, type)
      return { type }
    case 'tool-call':
      return { type, id: block.id, name: block.name, arguments: block.arguments.length ? block.arguments : '' }
    case 'tool-result':
      return { type, toolCallId: block.toolCallId, content: texts(block.content) }
    case 'reasoning': {
      if (replay === false) return { type }
      if (replay !== 'auto') return { type, text: block.text.length ? block.text : '' }
      const state = block.providerState as { protocol?: string; model?: string; field?: string } | undefined
      if (state?.protocol !== 'openai-chat-completions' || state.model !== model) return { type }
      if (state.field !== 'reasoning_content' && state.field !== 'reasoning' && state.field !== 'think-tag') return { type }
      const providerState = { protocol: 'openai-chat-completions', model, field: state.field }
      return { type, providerState, text: block.text.length ? block.text : '' }
    }
    default: return { type }
  }
}

export function readHistory(request: ProtocolRequest, options: ProtocolRequest['options'], messages: readonly Message[], dialect: ChatCompletionsDialect) {
  const rows: (object | string)[] = []
  const values: string[] = []
  let tags = ''
  const systems = messages.filter(message => message.role === 'system')
  for (const message of systems) rows.push({ role: 'system', content: texts(message.content) })
  const system = request.options.system === undefined ? undefined : request.options.system
  const systemRole = system || systems.length ? dialect.systemRole : undefined
  const replay = dialect.reasoningReplay === false ? false : dialect.reasoningReplay ?? 'auto'
  const model = replay === false ? '' : options.model
  const turns = options.messages
  // The reverse scan stops at the first user turn. Older sources are opaque.
  let start = 0
  for (let i = turns.length - 1; i >= 0; i--) {
    const message = turns[i]
    if (message?.role !== 'user') continue
    if (message.source?.kind === 'app' || message.source?.kind === 'tool') continue
    if (message.content.some(block => block.type !== 'tool-result')) {
      start = i + 1
      break
    }
  }
  options.messages.forEach((message, index) => {
    if (message.role === 'system') return
    const active = message.role === 'assistant' && index >= start && replay !== false
    const replayable = active && (replay !== 'auto' ||
      (message.source?.kind === 'model' && message.source.replayState !== undefined))
    const role = message.role
    // Hold the first field in a local. A complete single-text slot needs
    // neither a temporary block array nor a second copy of its message.
    type Field = ReturnType<typeof blockFields>
    let head: Field | undefined
    let rest: Field[] | undefined
    for (const block of message.content) {
      const field = blockFields(block, replayable ? replay : false, model)
      if (head === undefined) head = field
      else (rest ??= [head]).push(field)
    }
    if (!rest && typeof head === 'string' && head.length && tags.length === rows.length &&
      (role === 'user' || role === 'assistant')) {
      tags += role === 'assistant' ? '\x03' : index >= start ? '\x02' : '\x01'
      values.push(head)
      rows.push(head)
      return
    }
    const fields = rest ?? (head === undefined ? [] : [head])
    const content = fields.map(field => typeof field === 'string' ? { type: 'text', text: field } : field)
    // Only the two source facts used by the codec cross this boundary.
    const source = role === 'user' && index >= start ? { kind: 'app' }
      : replayable ? { kind: 'model', replayState: null } : undefined
    if (tags.length === rows.length) {
      const first = content[0]
      const call = content.length === 2 && first?.type === 'reasoning' ? content[1]
        : content.length === 1 ? first : undefined
      if (role === 'assistant' && call?.type === 'tool-call' && 'id' in call &&
        typeof call.id === 'string' && typeof call.name === 'string' &&
        typeof call.arguments === 'string' && call.arguments.length) {
        values.push(call.id, call.name, call.arguments)
        tags += content.length === 2 ? '\x05' : '\x04'
      } else if (role === 'user' && content.length === 1 && first?.type === 'tool-result' &&
        'toolCallId' in first && typeof first.toolCallId === 'string' && first.content?.length === 1 &&
        typeof first.content[0]?.text === 'string') {
        values.push(first.toolCallId, first.content[0].text)
        tags += '\x06'
      }
    }
    rows.push({ role, content, source })
  })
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
