import { expect, it } from 'vitest'
import type { ContentBlock, Message } from '@alvin0/ai-agent-sdk-core'
import type {
  ProtocolRequest, ProtocolSseEvent, ProtocolStreamChunk,
} from '../../packages/protocol-openai-chat-completions/src/contract.ts'
import { serializeChatCompletionsRequest } from '../../packages/protocol-openai-chat-completions/src/serialize.ts'
import {
  createThinkSplitter, type ThinkSegment,
} from '../../packages/protocol-openai-chat-completions/src/think-tags.ts'
import { translateChatCompletionsStream } from '../../packages/protocol-openai-chat-completions/src/translate.ts'
import { DEFAULT_DIALECT } from '../../packages/protocol-openai-chat-completions/src/wire.ts'

async function* events(data: readonly string[]): AsyncIterable<ProtocolSseEvent> {
  for (const payload of data) yield { event: undefined, data: payload }
}

function request(content: readonly ContentBlock[]): ProtocolRequest {
  const message = { role: 'assistant', source: { kind: 'model' }, content } as Message
  const model = { provider: 'test', id: 'fixture', name: 'Fixture' }
  return { model, options: { provider: model.provider, model: model.id, messages: [message] } }
}

it('releases tools by numeric wire index while retaining arrival-assigned block indexes and UTF-16', async () => {
  const rawArguments = '"\ud800"'
  const first = JSON.stringify({ choices: [{ index: 7, delta: { tool_calls: [
    { index: 999, id: 'later', function: { name: 'run', arguments: rawArguments } },
    { index: -1.5, id: 'earlier', function: { name: 'run', arguments: '{}' } },
  ] } }] }).replace('"index":999', '"index":1e400')
  const terminal = JSON.stringify({ choices: [
    { index: 0, delta: { content: 'ignored' }, finish_reason: 'stop' },
    { index: 7, finish_reason: 'function_call' },
  ] })
  const chunks: ProtocolStreamChunk[] = []
  for await (const chunk of translateChatCompletionsStream(events([first, terminal]), 'Fixture')) chunks.push(chunk)
  expect(chunks.filter(chunk => chunk.type === 'tool-call-delta')).toMatchObject([
    { id: 'earlier', index: 1, argumentsDelta: '{}' },
    { id: 'later', index: 0, argumentsDelta: rawArguments },
  ])
  expect(chunks.at(-1)).toEqual({ type: 'finish', reason: { kind: 'tool-calls' } })
})

it('parses trailing frames in the codec after the selected choice finishes', async () => {
  const data = events(['{"choices":[{"index":7,"finish_reason":"stop"}]}', '__reflected_choice__'])
  await expect(translateChatCompletionsStream(data, 'Fixture').next()).rejects.toMatchObject({
    code: 'MALFORMED_RESPONSE',
    cause: expect.any(SyntaxError),
  })
})

it('reads the input object before serializing assistant and tool-result groups', () => {
  const later = new Error('tool result getter')
  const content = [
    { type: 'text', text: { toString() { throw new Error('would run only during coercion') } } },
    { type: 'tool-result', toolCallId: 'tool', get content() { throw later } },
  ] as unknown as readonly ContentBlock[]
  expect(() => serializeChatCompletionsRequest(request(content), DEFAULT_DIALECT)).toThrow(later)
})

it('keeps separate flush decisions for assistant and user groups with the same parts', () => {
  const blocks = [
    { type: 'text', text: 'text' },
    { type: 'image', source: { kind: 'url', url: 'https://example.invalid/image' } },
    { type: 'tool-call', id: 't', name: 'tool', arguments: '{}' },
  ] as const as unknown as readonly ContentBlock[]
  const roles = ['user', 'assistant', 'assistant', 'user'] as const
  for (const role of roles) {
    for (let mask = 0; mask < 8; mask++) {
      const content = blocks.filter((_, index) => (mask & (1 << index)) !== 0)
      const input = request(content)
      const messages = [{ ...input.options.messages[0]!, role }]
      const wire = serializeChatCompletionsRequest({ ...input, options: { ...input.options, messages } }, DEFAULT_DIALECT)
      if (mask === 0 || (role === 'user' && mask === 4)) {
        expect(wire.messages).toEqual([])
      } else {
        expect(wire.messages).toHaveLength(1)
        expect(wire.messages[0]?.role).toBe(role)
        if (role === 'user') expect(Array.isArray(wire.messages[0]?.content)).toBe((mask & 2) !== 0)
      }
    }
  }
})

it.each([
  '\ufeff \n<think>\r\n\ud800🧪</think>\r\n \udc00',
  '\u1680<think> \t</think>\r\r\nanswer',
  '<think>answer </th',
  '<think> first  </think>\n\n',
  '  <thi',
  'ordinary <think> payload </think>',
  '\u0085<think>ordinary</think>',
  '\ufeff\n\u2000',
])('matches UTF-16 think splitting and terminal flushing for %j', input => {
  for (let first = 0; first <= input.length; first++) {
    for (let second = first; second <= input.length; second++) {
      const compiled = createThinkSplitter()
      const reference = new ArchivedThinkSplitter()
      const chunks = [input.slice(0, first), input.slice(first, second), input.slice(second)]
      for (const chunk of chunks) expect(compiled.push(chunk)).toEqual(reference.push(chunk))
      expect(compiled.flush()).toEqual(reference.flush())
    }
  }
})

it.each([
  [' \t<thi', `nk>${'🧪\ud800'.repeat(300)}</th`, 'ink>\n answer'],
  ['<think>\r\n', `${'🧪\ud800'.repeat(300)}</th`, 'ink>\n answer'],
  ['<think>reasoning </th', `ink>\r\n${'\ud800'.repeat(600)}`, 'tail'],
  ['<think></think>\r\n', `\r\n${'\udc00'.repeat(600)}`, 'tail'],
  [' '.repeat(300), ' '.repeat(300), '<thi'],
])('keeps chunk boundaries above the historical WASM copy budget', (...chunks) => {
  const compiled = createThinkSplitter()
  const reference = new ArchivedThinkSplitter()
  for (const chunk of chunks) expect(compiled.push(chunk)).toEqual(reference.push(chunk))
  expect(compiled.flush()).toEqual(reference.flush())
})

// Archived TypeScript oracle for exhaustive fragment boundaries.
const OPEN = '<think>'
const CLOSE = '</think>'
type Mode = 'detect' | 'think' | 'after-think' | 'text'

class ArchivedThinkSplitter {
  private mode: Mode = 'detect'
  private buffer = ''
  /** Whether any non-whitespace reasoning has been released yet. */
  private thinking = false

  push(chunk: string): ThinkSegment[] {
    switch (this.mode) {
      case 'text': return chunk.length === 0 ? [] : [{ kind: 'text', text: chunk }]
      case 'detect': return this.detect(chunk)
      case 'think': return this.think(chunk)
      case 'after-think': return this.afterThink(chunk)
    }
  }

  /** Release whatever is still held back once the stream has ended. */
  flush(): ThinkSegment[] {
    const held = this.buffer
    this.buffer = ''
    // Whitespace alone carries nothing; emitting it would open an empty block,
    // after any tool call that arrived in the meantime.
    if (held.trim().length === 0) return []
    // Inside a think block only a possible `</think>` prefix is ever held (the
    // rest of an unterminated thought was already released as reasoning), so a
    // cut-off close tag is dropped. An undecided prefix such as `<thi` is text.
    if (this.mode === 'think') return []
    return [{ kind: 'text', text: held }]
  }

  private detect(chunk: string): ThinkSegment[] {
    this.buffer += chunk
    const trimmed = this.buffer.trimStart()
    if (trimmed.length === 0) return []
    if (trimmed.startsWith(OPEN)) {
      this.mode = 'think'
      this.buffer = ''
      return this.think(trimmed.slice(OPEN.length))
    }
    if (OPEN.startsWith(trimmed)) return [] // still possibly a tag; wait
    this.mode = 'text'
    const text = this.buffer
    this.buffer = ''
    return [{ kind: 'text', text }]
  }

  private think(chunk: string): ThinkSegment[] {
    // Leading whitespace is template padding (`<think>\n`); dropping it keeps an
    // empty think block — thinking disabled — from producing a blank thought.
    this.buffer += chunk
    if (!this.thinking) this.buffer = this.buffer.trimStart()
    const close = this.buffer.indexOf(CLOSE)
    if (close >= 0) {
      const reasoning = this.buffer.slice(0, close)
      const rest = this.buffer.slice(close + CLOSE.length)
      this.buffer = ''
      this.mode = 'after-think'
      return [
        ...reasoning.trim().length === 0 ? [] : [{ kind: 'reasoning' as const, text: reasoning }],
        ...this.afterThink(rest),
      ]
    }
    const hold = partialSuffix(this.buffer, CLOSE)
    const ready = this.buffer.slice(0, this.buffer.length - hold)
    this.buffer = this.buffer.slice(this.buffer.length - hold)
    if (ready.length === 0) return []
    this.thinking = true
    return [{ kind: 'reasoning', text: ready }]
  }

  /**
   * Drop the line breaks a template puts between `</think>` and the answer.
   * Only line breaks: leading spaces may be the answer's own indentation.
   */
  private afterThink(chunk: string): ThinkSegment[] {
    const text = chunk.replace(/^(?:\r?\n)+/, '')
    if (text.length === 0) return []
    this.mode = 'text'
    return [{ kind: 'text', text }]
  }
}

/** Length of the longest suffix of `value` that is a proper prefix of `tag`. */
function partialSuffix(value: string, tag: string): number {
  for (let length = Math.min(tag.length - 1, value.length); length > 0; length--) {
    if (value.endsWith(tag.slice(0, length))) return length
  }
  return 0
}
