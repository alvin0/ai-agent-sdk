import { describe, expect, it } from 'vitest'
import { BlockAssembler } from '@alvin0/ai-agent-sdk-core'
import type { StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { ToolCallId } from '@alvin0/ai-agent-sdk-core'

const source = { kind: 'model', provider: 'p', model: 'm' } as const

function feed(chunks: readonly StreamChunk[]): BlockAssembler {
  const assembler = new BlockAssembler()
  for (const chunk of chunks) assembler.push(chunk)
  return assembler
}

describe('BlockAssembler', () => {
  it('assembles text from deltas with no block-start', () => {
    // Tolerating delta-only protocols matters: not every provider announces a
    // block before streaming into it.
    const assembler = feed([
      { type: 'text-delta', index: 0, text: 'he' },
      { type: 'text-delta', index: 0, text: 'llo' },
    ])
    expect(assembler.blocks()).toEqual([{ type: 'text', text: 'hello' }])
  })

  it('preserves first-seen order rather than sorting indexes', () => {
    const assembler = feed([
      { type: 'text-delta', index: 5, text: 'first' },
      { type: 'text-delta', index: 1, text: 'second' },
    ])
    expect(assembler.blocks().map(b => (b.type === 'text' ? b.text : ''))).toEqual([
      'first',
      'second',
    ])
  })

  it('treats block-end as authoritative over accumulated deltas', () => {
    const assembler = feed([
      { type: 'text-delta', index: 0, text: 'partial' },
      { type: 'block-end', index: 0, block: { type: 'text', text: 'authoritative' } },
    ])
    expect(assembler.blocks()).toEqual([{ type: 'text', text: 'authoritative' }])
  })

  it('ignores deltas that arrive after a block closed', () => {
    // A misbehaving adapter must not be able to corrupt a block a consumer has
    // already been told is final, nor grow memory without bound.
    const assembler = feed([
      { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } },
      { type: 'text-delta', index: 0, text: ' straggler' },
    ])
    expect(assembler.blocks()).toEqual([{ type: 'text', text: 'done' }])
  })

  it('keeps the first block-end when a second arrives', () => {
    const assembler = feed([
      { type: 'block-end', index: 0, block: { type: 'text', text: 'first' } },
      { type: 'block-end', index: 0, block: { type: 'text', text: 'second' } },
    ])
    expect(assembler.blocks()).toEqual([{ type: 'text', text: 'first' }])
  })

  it('drops tool calls when the response hit the token cap', () => {
    // A call truncated mid-arguments has incomplete JSON; executing it would act
    // on arguments the model never finished choosing.
    const assembler = feed([
      { type: 'text-delta', index: 0, text: 'thinking out loud' },
      {
        type: 'tool-call-delta',
        index: 1,
        id: ToolCallId('call_1'),
        name: 'search',
        argumentsDelta: '{"q":"unfin',
      },
      { type: 'finish', reason: { kind: 'max-tokens' } },
    ])
    expect(assembler.blocks()).toEqual([{ type: 'text', text: 'thinking out loud' }])
  })

  it('keeps tool calls on a normal stop', () => {
    const assembler = feed([
      {
        type: 'tool-call-delta',
        index: 0,
        id: ToolCallId('call_1'),
        name: 'search',
        argumentsDelta: '{"q":"x"}',
      },
      { type: 'finish', reason: { kind: 'tool-calls' } },
    ])
    expect(assembler.blocks()).toEqual([
      { type: 'tool-call', id: 'call_1', name: 'search', arguments: '{"q":"x"}' },
    ])
  })

  it('prunes replay entries in step with dropped blocks', () => {
    const assembler = feed([
      { type: 'text-delta', index: 0, text: 'kept' },
      { type: 'tool-call-delta', index: 1, id: ToolCallId('c'), name: 't', argumentsDelta: '{' },
      {
        type: 'finish',
        reason: { kind: 'max-tokens' },
        replayState: { response: { id: 'r' }, blocks: ['keep-me', 'drop-me'] },
      },
    ])
    expect(assembler.replayState).toEqual({ response: { id: 'r' }, blocks: ['keep-me'] })
  })

  it('discards a replay envelope whose entries do not align', () => {
    // A misaligned mapping is worse than none, because a caller cannot tell.
    const assembler = feed([
      { type: 'text-delta', index: 0, text: 'one' },
      { type: 'finish', reason: { kind: 'stop' }, replayState: { response: {}, blocks: ['a', 'b'] } },
    ])
    expect(assembler.replayState).toBeUndefined()
  })

  it('omits tool calls and blank text from an interrupted prefix', () => {
    const assembler = feed([
      { type: 'text-delta', index: 0, text: 'real content' },
      { type: 'text-delta', index: 1, text: '   ' },
      { type: 'tool-call-delta', index: 2, id: ToolCallId('c'), name: 't', argumentsDelta: '{}' },
    ])
    expect(assembler.interruptedBlocks()).toEqual([{ type: 'text', text: 'real content' }])
  })

  it('projects canonical and interrupted text without cloning closed blocks or rewriting code units', () => {
    const text = { type: 'text', text: '\ud83d' } as const
    const assembler = feed([
      { type: 'block-end', index: 44, block: text },
      { type: 'text-delta', index: 92, text: '\ufeff\u00a0' },
      { type: 'block-end', index: 2, block: { type: 'native-tool-call', id: 'native', name: 'lookup', content: [] } },
      { type: 'reasoning-delta', index: 9, text: 'reasoning', kind: 'summary' },
      { type: 'text-delta', index: 11, text: '\udc36' },
    ])
    const canonical = assembler.textBlocks()
    expect(canonical).toEqual([
      { index: 44, block: text, beforeNativeCall: true },
      { index: 92, block: { type: 'text', text: '\ufeff\u00a0' }, beforeNativeCall: true },
      { index: 11, block: { type: 'text', text: '\udc36' }, beforeNativeCall: false },
    ])
    expect(canonical[0]?.block).toBe(text)
    const interrupted = assembler.interruptedBlocks()
    expect(interrupted).toEqual([
      text, { type: 'reasoning', text: 'reasoning', kind: 'summary' }, { type: 'text', text: '\udc36' },
    ])
    expect(interrupted[0]).toBe(text)
  })

  it('retains text at a boundary whose getter changes after the reverse scan', () => {
    let reads = 0
    const boundary = {
      get type() { return ++reads === 1 ? 'native-tool-call' : 'text' },
      text: 'boundary text',
    } as const
    const assembler = feed([
      { type: 'text-delta', index: 20, text: 'before' },
      { type: 'block-end', index: 9, block: boundary as Extract<StreamChunk, { type: 'block-end' }>['block'] },
      { type: 'text-delta', index: 40, text: 'after' },
    ])
    reads = 0

    const canonical = assembler.textBlocks()
    expect(canonical.map(({ index, beforeNativeCall }) => [index, beforeNativeCall]))
      .toEqual([[20, true], [9, false], [40, false]])
    expect(canonical[1]?.block).toBe(boundary)
    expect(reads).toBe(3)
  })

  it('projects the original forward range when a block getter appends text', () => {
    const assembler = new BlockAssembler()
    let reads = 0
    let active = false
    const block = {
      get type() {
        if (active && ++reads === 2) assembler.push({ type: 'text-delta', index: 93, text: 'appended' })
        return 'text' as const
      },
      text: 'initial',
    }
    assembler.push({ type: 'block-end', index: 14, block })
    active = true

    const first = assembler.textBlocks()
    expect(first.map(entry => entry.index)).toEqual([14])
    expect(first[0]?.block).toBe(block)
    expect(assembler.textBlocks().map(entry => entry.index)).toEqual([14, 93])
  })

  it('defaults the finish reason to stop', () => {
    expect(feed([]).finish).toEqual({ kind: 'stop' })
  })

  it('produces a frozen message so shared history cannot be rewritten', () => {
    const message = feed([{ type: 'text-delta', index: 0, text: 'hi' }]).message(source)
    expect(Object.isFrozen(message)).toBe(true)
    expect(Object.isFrozen(message.content)).toBe(true)
    expect(message.role).toBe('assistant')
  })

  it('labels a cut-off reasoning block only when every delta agreed on its kind', () => {
    // A block cut off before block-end is rebuilt from deltas; a summary
    // label on raw reasoning would publish it.
    const kinds = (deltas: Array<'summary' | 'content' | undefined>) => feed(deltas.map(kind => ({
      type: 'reasoning-delta' as const, index: 0, text: 'x', ...kind === undefined ? {} : { kind },
    }))).blocks()[0]
    expect(kinds(['summary', 'summary'])).toEqual({ type: 'reasoning', text: 'xx', kind: 'summary' })
    expect(kinds(['content'])).toEqual({ type: 'reasoning', text: 'x', kind: 'content' })
    expect(kinds(['content', 'summary'])).toEqual({ type: 'reasoning', text: 'xx' })
    expect(kinds(['summary', undefined])).toEqual({ type: 'reasoning', text: 'xx' })
    expect(kinds([undefined, 'summary'])).toEqual({ type: 'reasoning', text: 'xx' })
    expect(kinds([undefined])).toEqual({ type: 'reasoning', text: 'x' })
  })
})
