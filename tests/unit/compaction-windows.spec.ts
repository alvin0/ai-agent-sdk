import { describe, expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { sanitizeForSummary } from '../../packages/core/src/agent/memory/compaction-content.ts'
import { createReplayCharacterBudget } from '../../packages/core/src/agent/memory/summary-replay-windows.ts'
import { pruneToolResults } from '../../packages/core/src/agent/memory/surface-compaction.ts'
import {
  createMessage, createToolResultMessage,
  type Message, type ToolCallBlock,
} from '../../packages/core/src/message/index.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'

function createToolHistory(texts: readonly string[]): History {
  const callId = ToolCallId('read-window')
  const content = texts.map(text => ({ type: 'text' as const, text }))
  const history = new History()
  history.append({
    kind: 'tool-result',
    callId,
    message: createToolResultMessage({ callId, content, isError: false }),
    result: { isError: false, value: texts, content },
  })
  return history
}

function resultTexts(message: Message): readonly string[] {
  return message.content.flatMap(block => block.type === 'tool-result'
    ? block.content.flatMap(child => child.type === 'text' ? [child.text] : []) : [])
}

describe('compaction character windows', () => {
  it('prunes each tool text by code point and preserves the original tool event', () => {
    const first = '😀\ud800' + 'x'.repeat(70) + '\udc00🚀'
    const last = '\udc00🚀' + 'x'.repeat(67) + '😀\ud800'
    const input = [first, 'short', last]
    const history = createToolHistory(input)
    const original = history.entries()[0]
    const compatibility = createToolHistory(input)
    expect(pruneToolResults(history, history.surface(), 120)).toBe(1)
    expect(pruneToolResults(compatibility, [...compatibility.surface()], 120)).toBe(1)
    const marker = '\n…[tool result pruned for context]…\n'
    const expected = ['😀\ud800' + marker + '\udc00🚀', 'short', '\udc00🚀' + marker + '😀\ud800']
    expect(resultTexts(history.messages()[0]!)).toEqual(expected)
    expect(resultTexts(compatibility.messages()[0]!)).toEqual(expected)
    expect(history.entries()[0]).toBe(original)
    expect(history.entries()[1]?.event).toMatchObject({
      kind: 'compaction-prune', charsBefore: [...first].length + 5 + [...last].length, charsAfter: 85,
    })
    expect(history.entries()[1]?.event).toEqual(compatibility.entries()[1]?.event)
  })

  it('retains a minimum one-code-point head per oversized block', () => {
    const input = Array.from({ length: 48 }, (_, index) => index % 2 === 0 ? '😀rest' : '\ud800rest')
    const history = createToolHistory(input)
    expect(pruneToolResults(history, history.surface(), 0)).toBe(1)
    expect(resultTexts(history.messages()[0]!)).toEqual(input.map(text => [...text][0]))
    expect(history.entries()[1]?.event).toMatchObject({ charsAfter: 48 })
  })

  it('shares replay budget across message leaves and slices in UTF-16 units', () => {
    const call: ToolCallBlock = {
      type: 'tool-call', id: ToolCallId('read'), name: 'tool', arguments: 'a'.repeat(80),
    }
    const first = createMessage({
      role: 'assistant', source: { kind: 'model', provider: 'test', model: 'test' },
      content: [{ type: 'text', text: '😀' + 'x'.repeat(100) + '😀' }, call],
    })
    const second = createMessage({
      role: 'user', source: { kind: 'user' },
      content: [call, { type: 'text', text: 'peek-rest' }],
    })
    const budget = createReplayCharacterBudget(55)
    const compatibility = { remaining: 55 }
    const prepared = [first, second].map(message => sanitizeForSummary(message, 32, budget).content)
    expect(prepared).toEqual([first, second].map(message => sanitizeForSummary(message, 32, compatibility).content))
    expect(prepared[0]).toEqual([
      { type: 'text', text: '\ud83d\n…[truncated for compaction]…\n\ude00' },
      { ...call, arguments: '{"_compacted":true}' },
    ])
    expect(prepared[1]).toEqual([{ ...call, arguments: '{}' }, { type: 'text', text: 'peek' }])
    expect(budget.remaining).toBe(0)
  })

  it('keeps snapshot accessor and caller-owned budget reads in their original order', () => {
    const source = { kind: 'model' as const, provider: 'test', model: 'test' }
    const initial = createMessage({ role: 'assistant', source, content: [] })
    const observations: string[] = []
    let value = 5
    const budget = {
      get remaining() { observations.push('get budget'); return value },
      set remaining(next: number) { observations.push('set budget'); value = next },
    }
    const tool = {
      type: 'tool-call' as const, id: ToolCallId('read'), name: 'tool',
      get arguments() { observations.push('read arguments'); return 'xx' },
    }
    const message: Message = { ...initial, content: [
      tool,
      { type: 'text', get text() { observations.push('read text'); return 'after' } },
    ] }
    expect(sanitizeForSummary(message, 5, budget).content.at(-1)).toEqual({ type: 'text', text: 'aft' })
    expect(observations).toEqual([
      'read arguments', 'read arguments', 'get budget', 'get budget', 'set budget',
      'read text', 'get budget', 'get budget', 'set budget',
    ])
  })
})
