import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { classifyTextPhases, dropDuplicateToolCalls, textOf } from '../../packages/core/src/agent/loop/turn/content.ts'
import type { ContentBlock } from '../../packages/core/src/message/content.ts'
import { ToolCallId } from '../../packages/core/src/primitives/brand.ts'

it('classifies an unlabelled block at the reverse-scan boundary from its forward tag', () => {
  let boundaryReads = 0
  const boundary = {
    get type() { return ++boundaryReads === 1 ? 'native-tool-call' : 'text' },
    text: 'boundary',
  } as ContentBlock
  const first = { type: 'text' as const, text: 'preamble' }
  const last = { type: 'text' as const, text: 'answer', phase: 'final-answer' as const }
  const classified = classifyTextPhases([first, boundary, last], false, false)
  expect(classified).toEqual([
    { ...first, phase: 'commentary' },
    { type: 'text', text: 'boundary', phase: 'final-answer' },
    last,
  ])
  expect(classified[2]).toBe(last)
  expect(boundaryReads).toBe(3)
})

it('rereads phases only when no explicit final text was observed', () => {
  const seen: string[] = []
  let reads = 0
  const changing = {
    type: 'text' as const,
    get phase() {
      seen.push('changing.phase')
      return ++reads === 1 ? undefined : 'commentary' as const
    },
    get text() { seen.push('changing.text'); return 'mutable' },
  }
  const remaining = {
    type: 'text' as const,
    get phase() { seen.push('remaining.phase'); return undefined },
    get text() { seen.push('remaining.text'); return 'implicit' },
  }
  expect(textOf([changing, remaining] as ContentBlock[])).toBe('implicit')
  expect(seen).toEqual(['changing.phase', 'remaining.phase', 'changing.phase', 'remaining.phase', 'remaining.text'])
  seen.length = 0
  reads = 0
  expect(textOf([changing, { type: 'text', phase: 'final-answer', text: 'explicit' }] as ContentBlock[]))
    .toBe('explicit')
  expect(seen).toEqual(['changing.phase'])
})

it('uses each tool-call getter reading at its original admission, record and drop point', () => {
  const seen: string[] = []
  const call = (tag: string, values: string[]): ContentBlock => ({
    type: 'tool-call', name: 'test', arguments: '{}',
    get id() { seen.push(tag); return ToolCallId(values.shift()!) },
  })
  const first = call('first', ['valid', 'probe', '\ud800'])
  const second = call('second', ['valid', 'probe', '\ufffd'])
  const third = call('third', ['valid', '\ud800', 'reported-id'])
  const result = dropDuplicateToolCalls([first, second, third], new History())
  expect(result.blocks).toHaveLength(2)
  expect(result.blocks[0]).toBe(first)
  expect(result.blocks[1]).toBe(second)
  expect(result.dropped).toEqual(['reported-id'])
  expect(seen).toEqual(['first', 'first', 'first', 'second', 'second', 'second', 'third', 'third', 'third'])
})

it('preserves the identity of opaque keys returned after the first id read', () => {
  const key = Symbol('provider-id')
  const call = (values: unknown[]): ContentBlock => ({
    type: 'tool-call', name: 'test', arguments: '{}',
    get id() { return ToolCallId(values.shift() as string) },
  })
  const first = call(['valid', 'lookup', key])
  const other = call(['valid', Symbol('provider-id'), 'different'])
  const duplicate = call(['valid', key, 'dropped'])
  const result = dropDuplicateToolCalls([first, other, duplicate], new History())
  expect(result.blocks).toHaveLength(2)
  expect(result.blocks[0]).toBe(first)
  expect(result.blocks[1]).toBe(other)
  expect(result.dropped).toEqual(['dropped'])
})
