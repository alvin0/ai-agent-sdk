import { expect, it } from 'vitest'
import type { ModelToolSchema } from '../../packages/core/src/contract/index.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import {
  estimateContextTokens, estimateMessageTokens, measureContextWithEstimates,
} from '../../packages/core/src/agent/memory/token-estimator.ts'
import { getRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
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

it('keeps ordinary batches and wide page or text values consistent with the compatibility path', () => {
  const ordinary = Array.from({ length: 20 }, () => authored([{ type: 'text', text: 'λ😀' }]))
  const input = { system: 'Read the attached contents.', messages: stored(...ordinary) }
  expect(measureContextWithEstimates(input)).toEqual(measureContextWithEstimates({ ...input, messages: ordinary }))

  const pdf = { type: 'document', source: { kind: 'url', url: 'https://example.test/report.pdf' } } as const
  const wide = [...ordinary, authored([pdf, { ...pdf, pages: Number.MAX_SAFE_INTEGER },
    { type: 'text', text: '😀'.repeat(35_000) }])]
  expect(measureContextWithEstimates({ ...input, messages: stored(...wide) }))
    .toEqual(measureContextWithEstimates({ ...input, messages: wide }))
})

it('keeps the captured width scan observable through a custom every accessor', () => {
  if (getRustRuntime()?.estimateContextCostPacked === undefined) return
  const messages = Array.from({ length: 20 }, () => authored([{ type: 'text', text: 'λ😀' }]))
  const input = { messages: stored(...messages) }
  const expected = estimateContextTokens(input)
  const descriptor = Object.getOwnPropertyDescriptor(Array.prototype, 'every')!
  const original: number[]['every'] = Array.prototype.every
  const widths: number[] = []
  let reads = 0
  let actual: number
  try {
    Object.defineProperty(Array.prototype, 'every', {
      configurable: true,
      get() {
        reads++
        return function(this: number[], predicate: Parameters<typeof original>[0]) {
          widths.push(this.length)
          return original.call(this, predicate)
        }
      },
    })
    actual = estimateContextTokens(input)
  } finally {
    Object.defineProperty(Array.prototype, 'every', descriptor)
  }
  expect(actual).toBe(expected)
  expect(reads).toBe(1)
  expect(widths).toEqual([63])
})

it('preserves estimates for a large context in narrow and wide transports', () => {
  const contents = Array.from({ length: 8_192 }, (): ContentBlock => ({ type: 'text', text: 'λ😀' }))
  const messages = Array.from({ length: 16 }, () => authored(contents))
  const persisted = stored(...messages)
  for (const system of ['λ😀', 'λ😀'.repeat(25_000)]) {
    const input = { system, messages: persisted }
    const compatible = measureContextWithEstimates({ ...input, messages })
    expect(estimateContextTokens(input)).toBe(compatible.total)
    expect(measureContextWithEstimates(input)).toEqual(compatible)
  }
})

it('keeps unknown document pages in the same budget as the compatibility estimator', () => {
  const document: ContentBlock = { type: 'document', source: { kind: 'url', url: 'https://example.test/report.pdf' } }
  const messages = Array.from({ length: 64 }, () => authored([document, { type: 'text', text: 'λ😀' }]))
  const input = { system: 'Summarize the reports.', messages: stored(...messages) }
  const compatible = measureContextWithEstimates({ ...input, messages })
  expect(estimateContextTokens(input)).toBe(compatible.total)
  expect(measureContextWithEstimates(input)).toEqual(compatible)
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
