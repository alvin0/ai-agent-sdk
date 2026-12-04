import { expect, it, vi } from 'vitest'
import type { ContentBlock, Message } from '@alvin0/ai-agent-sdk-core'
import type {
  ProtocolRequest, ProtocolSseEvent, ProtocolStreamChunk,
} from '../../packages/protocol-openai-chat-completions/src/contract.ts'
import {
  chatFlush, chatGroupAction, chatGroupParts,
} from '../../packages/protocol-openai-chat-completions/src/chat-policy.ts'
import { serializeChatCompletionsRequest } from '../../packages/protocol-openai-chat-completions/src/serialize.ts'
import {
  createThinkSplitter, LeadingThinkSplitter,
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

it('reads both index values after the selected choice finishes', async () => {
  const captured = new Error('second index read')
  const readIndex = vi.fn<() => number>().mockReturnValueOnce(7).mockImplementationOnce(() => { throw captured })
  const parse = JSON.parse
  const spy = vi.spyOn(JSON, 'parse').mockImplementation((payload: string) => payload === '__reflected_choice__'
    ? { choices: [{ get index() { return readIndex() } }] }
    : parse(payload))
  try {
    const data = events(['{"choices":[{"index":7,"finish_reason":"stop"}]}', '__reflected_choice__'])
    const stream = translateChatCompletionsStream(data, 'Fixture')
    await expect(stream.next()).rejects.toBe(captured)
    expect(readIndex).toHaveBeenCalledTimes(2)
  } finally {
    spy.mockRestore()
  }
})

it('flushes assistant content before reading the following result payload', () => {
  const earlier = new Error('earlier assistant content')
  const later = new Error('later tool result')
  const content = [
    { type: 'text', text: { toString() { throw earlier } } },
    { type: 'tool-result', toolCallId: 'tool', get content() { throw later } },
  ] as unknown as readonly ContentBlock[]
  expect(() => serializeChatCompletionsRequest(request(content), DEFAULT_DIALECT)).toThrow(earlier)
})

it('keeps separate flush decisions for assistant and user groups with the same parts', () => {
  const { text, image, call } = chatGroupParts
  const masks = [0, text, image, text | image, call, text | call, image | call, text | image | call]
  const user = [chatFlush.none, chatFlush.userText, chatFlush.userParts, chatFlush.userParts,
    chatFlush.discard, chatFlush.userText, chatFlush.userParts, chatFlush.userParts]
  const assistant = [chatFlush.none, ...Array<number>(7).fill(chatFlush.assistant)]
  for (const role of [false, true, true, false]) {
    expect(masks.map(mask => chatGroupAction(mask, role))).toEqual(role ? assistant : user)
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
      const reference = new LeadingThinkSplitter()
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
])('resumes think splitting after crossing the WASM copy budget', (...chunks) => {
  const compiled = createThinkSplitter()
  const reference = new LeadingThinkSplitter()
  for (const chunk of chunks) expect(compiled.push(chunk)).toEqual(reference.push(chunk))
  expect(compiled.flush()).toEqual(reference.flush())
})
