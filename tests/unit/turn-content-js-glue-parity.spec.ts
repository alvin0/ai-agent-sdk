import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { answeredWithImage, classifyTextPhases, dropDuplicateToolCalls, emitAssistantContent, hasImageOutput, recordAssistant, textOf } from
  '../../packages/core/src/agent/loop/turn/content.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { createMessage, type ContentBlock } from '../../packages/core/src/message/index.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'
import type { HistoryEvent } from '../../packages/core/src/agent/history/types.ts'
import { createSpanId, createTraceId } from '../../packages/core/src/agent/trace/trace.ts'

const fixture = new URL('../fixtures/parity/agent-loop/content-glue.json', import.meta.url)

it('replays turn projection, duplicate filtering, and oversized image retention', () => {
  const call = { type: 'tool-call', id: ToolCallId('one'), name: 'inspect', arguments: '{}' } as const
  const blocks = [{ type: 'text', text: 'working' }, call, { type: 'text', text: 'done', phase: 'final-answer' }] satisfies readonly ContentBlock[]
  const history = new History()
  history.append({ kind: 'assistant', message: createMessage({
    role: 'assistant', source: { kind: 'model', provider: 'test', model: 'fixture' }, content: [call],
  }) })
  const projected = classifyTextPhases(blocks)
  const dropped = dropDuplicateToolCalls(blocks, history)
  const inline = { type: 'image', source: { kind: 'base64', mediaType: 'image/png', data: 'YQ==' } } as const
  const message = createMessage({
    role: 'assistant', content: [inline], source: { kind: 'model', provider: 'test', model: 'fixture' },
  })
  let retained: Extract<HistoryEvent, { kind: 'assistant' }> | undefined
  const rejectingHistory = {
    append(event: typeof retained) {
      if (retained === undefined && event?.omittedImages === undefined) throw new RangeError('fixture entry limit')
      retained = event
    },
    entries() { return [{ seq: 1, event: retained }] },
  } as unknown as History
  recordAssistant(rejectingHistory, { kind: 'assistant', message })
  const actual = {
    projected, dropped, text: textOf(projected), hasImage: hasImageOutput([inline]),
    retained: { content: retained?.message.content, omittedImages: retained?.omittedImages },
    answeredWithImage: answeredWithImage(rejectingHistory),
  }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('keeps the first emission failure and stops before a subsequent assistant block', async () => {
  const message = createMessage({
    role: 'assistant', source: { kind: 'model', provider: 'test', model: 'fixture' },
    content: [{ type: 'text', text: 'first' }, { type: 'text', text: 'second' }],
  })
  const error = Object.freeze({ reason: 'consumer stopped' })
  const seen: string[] = []
  await expect(emitAssistantContent({
    message, trace: { traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null },
    finish: { kind: 'stop' }, calls: [], afterToolCallIds: [], timing: 'standalone',
  }, async event => {
    if (event.type === 'assistant-text') seen.push(event.text)
    throw error
  })).rejects.toBe(error)
  expect(seen).toEqual(['first'])
})
