import { expect, it } from 'vitest'
import type { ModelToolSchema } from '../../packages/core/src/contract/index.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import {
  estimateContextTokens, estimateMessageTokens, measureContextWithEstimates,
} from '../../packages/core/src/agent/memory/token-estimator.ts'
import { createMessage, type ContentBlock, type Message } from '../../packages/core/src/message/index.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'

function authored(content: readonly ContentBlock[]): Message {
  return createMessage({ role: 'user', source: { kind: 'user' }, content })
}

function stored(...messages: Message[]): readonly Message[] {
  const history = new History()
  for (const message of messages) history.append({ kind: 'user', message } as Parameters<History['append']>[0])
  return history.messages()
}

it('estimates nested groups, UTF-16 units, pages and multimodal detail without reading input payloads', () => {
  const document = (pages: number): ContentBlock => ({
    type: 'document', pages, source: { kind: 'url', url: 'https://example.test/report.pdf' },
  })
  const image: ContentBlock = { type: 'image', detail: 'low', source: { kind: 'url', url: 'https://example.test/a' } }
  const id = ToolCallId('fixture')
  const messages = stored(
    authored([document(Number.MAX_SAFE_INTEGER), image, { type: 'text', text: '\ud800ᘛ😀abc' }]),
    authored([{ type: 'tool-result', toolCallId: id, content: [
      { type: 'tool-result', toolCallId: id, content: [image, { type: 'text', text: 'nested' }] },
      document(2),
    ] }]),
  )
  const input = { system: '😀!\ud800x', messages }
  const compatible = measureContextWithEstimates({ ...input, messages: [...messages] })
  expect(estimateContextTokens(input)).toBe(compatible.total)
  expect(measureContextWithEstimates(input)).toEqual(compatible)
})

it('preserves the order of JSON fallbacks and custom schema reducer calls', () => {
  const reads: string[] = []
  const tool = {
    toJSON() { reads.push('json'); throw new Error('serialize through host fallback') },
    toString() { reads.push('string'); return 'λ😀' },
  } as unknown as ModelToolSchema
  const tools = [tool]
  Object.defineProperty(tools, 'reduce', {
    get() {
      reads.push('get-reduce')
      return function(this: typeof tools, reducer: (result: number, tool: ModelToolSchema) => number, initial: number) {
        expect(this).toBe(tools)
        reads.push('reduce')
        return reducer(initial, tool) + 123
      }
    },
  })
  const messages = stored(authored([{ type: 'text', text: 'hello' }]))
  const input = {
    get system() { reads.push('system'); return 'x' },
    get messages() { reads.push('messages'); return messages },
    get tools() { reads.push('tools'); return tools },
  }
  expect(estimateContextTokens(input)).toBe(149)
  expect(reads).toEqual(['system', 'system', 'messages', 'tools', 'get-reduce', 'reduce', 'json', 'string'])
})

it('keeps unusual detached inputs and opaque JavaScript message reducers compatible', () => {
  const invalid = authored([{ type: 'image', detail: 'unknown', source: {} } as unknown as ContentBlock])
  expect(estimateMessageTokens(invalid)).toBeNaN()
  const sparse = authored(new Array<ContentBlock>(2))
  expect(estimateMessageTokens(sparse)).toBe(4)
  const content = [] as unknown as ContentBlock[]
  Object.defineProperty(content, 'reduce', { value: () => 99 })
  const external = { ...sparse, content }
  expect(estimateMessageTokens(external)).toBe(103)
})
