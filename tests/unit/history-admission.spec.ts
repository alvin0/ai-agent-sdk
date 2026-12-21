import { describe, expect, it } from 'vitest'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { History, type HistoryEvent } from '@alvin0/ai-agent-sdk-core/agent'

const AT = '2026-08-30T00:00:00.000Z'

function user(text: string): HistoryEvent {
  return { kind: 'user', message: createTextMessage(text) }
}

function start(compactionId: string): HistoryEvent {
  return { kind: 'compaction-start', compactionId, trigger: 'manual', at: AT }
}

function summary(compactionId: string, shadowedSeqs: readonly number[]): HistoryEvent {
  return {
    kind: 'compaction-summary', compactionId, shadowedSeqs, summary: 'Summary',
    estimatedTokensBefore: 4, estimatedTokensAfter: 2, provider: 'test', model: 'model',
  }
}

function completed(compactionId: string): HistoryEvent {
  return { kind: 'compaction-end', compactionId, status: 'completed', at: AT }
}

describe('history admission indexes', () => {
  it.each([1, 512])('keeps the exact UTF-8 byte boundary for mixed Unicode text ×%d', copies => {
    const event = user('Tiếng Việt 日 🏔️ \ud800'.repeat(copies))
    const entry = { seq: 1, event, surfaceOp: 'append' }
    const bytes = new TextEncoder().encode(JSON.stringify(entry)).byteLength
    const exact = { maxEntryBytes: bytes, maxBytes: bytes }
    const overflow = { ...exact, maxEntryBytes: bytes - 1 }
    const history = new History(exact)
    expect(history.append(event)).toEqual(entry)
    expect(History.fromSnapshot(history.snapshot(), exact).entries()).toEqual([entry])
    expect(() => new History(overflow).append(event)).toThrow(/history entry exceeds/)
    expect(() => History.fromSnapshot(history.snapshot(), overflow)).toThrow(/history snapshot entry exceeds/)
  })

  it('preserves validation precedence and visibility when a replacement exceeds the byte budget', () => {
    const seed = createTextMessage('seed'.repeat(200))
    const accepted = user('small replacement')
    const surfaceOp = { op: 'replace', from: 1, to: 1 } as const
    const encoder = new TextEncoder()
    const maxBytes = encoder.encode(JSON.stringify({
      seq: 1, event: { kind: 'user', message: seed }, surfaceOp: 'append',
    })).byteLength + encoder.encode(JSON.stringify({ seq: 2, event: accepted, surfaceOp })).byteLength
    const history = new History({ maxBytes, maxEntryBytes: maxBytes })
    const committed = history.append({ kind: 'user', message: seed })
    const oversized = createTextMessage('too large'.repeat(48))

    expect(() => history.append({ kind: 'user', message: { ...oversized, id: seed.id } }, surfaceOp))
      .toThrow(/duplicate message id/)
    expect(() => history.append({ kind: 'user', message: oversized }, surfaceOp))
      .toThrow(`history reached its ${maxBytes}-byte limit`)
    expect(history.entries()).toEqual([committed])
    expect(history.generation()).toBe(0)
    expect(history.append(accepted, surfaceOp).seq).toBe(2)
    expect(history.surface().map(node => node.seq)).toEqual([2])
  })

  it('keeps visible sequences in sync across buffered batches, forks, and snapshot restore', () => {
    const history = new History()
    history.appendBatch(Array.from({ length: 130 }, (_, index) => ({ event: user('message ' + index) })))
    const exact = { op: 'replace', from: 128, to: 130, targets: [128, 130] } as const
    expect(() => history.appendBatch([
      { event: user('replacement'), surfaceOp: exact },
      { event: start('compaction') },
      { event: summary('compaction', [130]) },
    ])).toThrow(/shadowedSeqs references non-visible message 130/)

    history.append(user('replacement'), exact)
    const resumed = History.fromSnapshot(history.snapshot())
    resumed.append(start('compaction'))
    const retained = [127, 129, 131]
    expect(resumed.append(summary('compaction', retained)).seq).toBe(133)
    const surface = resumed.surface().slice(-3)
    expect(surface.map(node => node.seq)).toEqual([127, 131, 129])
    const messages = resumed.messages()
    expect(Object.isFrozen(messages)).toBe(true)
    expect(resumed.messages()).not.toBe(messages)
    surface.forEach((node, offset) => expect(messages.at(offset - surface.length)).toBe(node.message))
  })

  it('rolls back both compaction lifecycle and visible membership on a failed batch', () => {
    const history = new History()
    const seed = history.append(user('seed'))
    const id = 'replace'
    const replacement = { op: 'replace', from: seed.seq, to: seed.seq } as const
    expect(() => history.appendBatch([
      { event: start(id) },
      { event: user('replacement'), surfaceOp: replacement },
      { event: summary(id, [seed.seq]) },
    ])).toThrow(/shadowedSeqs references non-visible message 1/)
    expect(history.entries()).toEqual([seed])

    const committed = history.appendBatch([
      { event: start(id) },
      { event: summary(id, [seed.seq]) },
      { event: user('replacement'), surfaceOp: replacement },
      { event: completed(id) },
    ])
    expect(committed.map(entry => entry.seq)).toEqual([2, 3, 4, 5])
    expect(history.surface().map(node => node.seq)).toEqual([4])
  })

  it('rebuilds the lifecycle from a truncated snapshot using exact UTF-16 keys', () => {
    const history = new History()
    const seed = history.append(user('seed'))
    const left = '\ud800', right = '\ufffd'
    history.append(start(left))
    history.append(start(right))
    history.append(summary(left, [seed.seq]))
    history.append(summary(right, [seed.seq]))
    const snapshot = history.snapshot()
    const resumed = History.fromSnapshot({ version: snapshot.version, entries: snapshot.entries.slice(0, 4) })

    expect(() => resumed.append(completed(right))).toThrow(/completed without a compaction-summary/)
    expect(resumed.append(summary(right, [seed.seq])).seq).toBe(5)
    expect(resumed.append(completed(right)).seq).toBe(6)
    expect(() => resumed.append(summary(left, [seed.seq]))).toThrow(/duplicate compaction summary/)
    expect(resumed.append(completed(left)).seq).toBe(7)
  })

  it('ignores sparse replacement holes but rejects sparse compaction summary targets', () => {
    const history = new History()
    const seed = history.append(user('seed'))
    const targets = new Array<number>(1)
    const replacement = history.append(user('add'), { op: 'replace', from: seed.seq, to: seed.seq, targets })
    expect(history.surface().map(node => node.seq)).toEqual([seed.seq, replacement.seq])
    expect(history.messages()).toEqual(history.surface().map(node => node.message))
    history.append(start('sparse'))
    expect(() => history.append(summary('sparse', targets)))
      .toThrow(/shadowedSeqs references non-visible message undefined/)
    expect(history.append(summary('sparse', [seed.seq, replacement.seq])).seq).toBe(4)
    expect(history.append(completed('sparse')).seq).toBe(5)
  })

  it('replaces real targets beside holes and preserves the earliest visible position', () => {
    const history = new History()
    const first = history.append(user('first'))
    const second = history.append(user('second'))
    const targets = new Array<number>(2)
    targets[1] = first.seq
    const replacement = history.append(user('replacement'), {
      op: 'replace', from: first.seq, to: second.seq, targets,
    })
    expect(history.surface().map(node => node.seq)).toEqual([replacement.seq, second.seq])
    expect(history.messages()).toEqual(history.surface().map(node => node.message))
  })

  it('admits the detached lifecycle ID after the byte preflight and clone', () => {
    const history = new History()
    const seed = history.append(user('seed'))
    history.append(start('detached'))
    let reads = 0
    const candidate = {
      ...summary('unused', [seed.seq]),
      get compactionId() { return ++reads === 1 ? 'preflight' : 'detached' },
    } as HistoryEvent
    const entry = history.append(candidate)
    expect(reads).toBe(2)
    expect(entry.event).toMatchObject({ compactionId: 'detached' })
    expect(history.append(completed('detached')).seq).toBe(4)
  })
})

describe('detached append prefix', () => {
  it('preserves detached identities and ID claims across a change of operation', () => {
    const history = new History()
    const first = history.append(user('one'))
    const input = createTextMessage('two')
    const block = { type: 'text' as const, text: 'two' }
    const second = history.append({ kind: 'user', message: { ...input, content: [block] } })
    block.text = 'changed'
    expect(history.entries()[0]).toBe(first)
    expect(history.entries()[1]).toBe(second)
    expect(second.event).toMatchObject({ message: { content: [{ text: 'two' }] } })
    expect(Object.isFrozen(second)).toBe(true)
    expect(Object.isFrozen(second.event)).toBe(true)
    expect(() => history.append(second.event)).toThrow(/duplicate message id/)
    const [third] = history.appendBatch([{ event: user('three') }])
    expect(third?.seq).toBe(3)
    expect(history.entries()[0]).toBe(first)
    expect(history.entries()[1]).toBe(second)
    expect(history.messages().map(m => m.id)).toEqual([expect.any(String), input.id, expect.any(String)])
  })

  it('preserves UTF-16 text and exact cumulative bytes through promotion', () => {
    const events = [user('日本語\uE000'), user('\ud800\n🪴'), user('last')]
    const sizes = events.map((event, index) => new TextEncoder().encode(
      JSON.stringify({ seq: index + 1, event, surfaceOp: 'append' }),
    ).byteLength)
    const history = new History({ maxBytes: sizes[0]! + sizes[1]!, maxEntryBytes: Math.max(...sizes) })
    const prefix = [history.append(events[0]!), history.append(events[1]!)]
    expect(() => history.append(events[2]!)).toThrow(RangeError)
    expect(history.entries()).toEqual(prefix)
    expect(history.snapshot().entries.map(row => row.event)).toEqual(events.slice(0, 2))
  })

  it('keeps omitted JSON fields observable and validates the actual clone', () => {
    const history = new History()
    history.append(user('seed'))
    const message = createTextMessage('two')
    const extra = { ...message, extension: undefined }
    const second = history.append({ kind: 'user', message: extra })
    expect(second.event.kind === 'user' && Object.hasOwn(second.event.message, 'extension')).toBe(true)
    expect(history.entries()[1]).toBe(second)
  })
})

describe('mixed history writes', () => {
  it('keeps references, extension keys and aliasing across tool turns and hydration', () => {
    const history = new History()
    const callId = 'chart'
    const image = { type: 'image', source: { kind: 'file', fileId: 'chart-id' } }
    const source = { kind: 'model', provider: 'fixture', model: 'gpt-6-luna' }
    const events = [
      user('before'),
      { kind: 'assistant', message: { id: 'a', role: 'assistant', source, content: [
        { type: 'reasoning', kind: 'summary', text: 'Read the chart.' },
        { type: 'tool-call', id: callId, name: 'read', arguments: '{}' },
      ] }, usage: { inputTokens: 12, outputTokens: 7 } },
      { kind: 'tool-call', callId, name: 'read', rawArguments: '{}' },
      { kind: 'tool-result', callId, message: { id: 'r', role: 'user', source: { kind: 'tool', callId },
        content: [{ type: 'tool-result', toolCallId: callId, content: [image] }] },
        result: { isError: false, content: [image], value: null } },
      { kind: 'assistant', message: { id: 'answer', role: 'assistant', source,
        trace: { tag: '日本語\ud800' }, content: [{ type: 'text', text: 'Done.' }] } },
      user('after'),
    ] as HistoryEvent[]
    const expected = JSON.stringify(events)
    const rows = events.map(event => history.append(event))
    image.source.fileId = 'changed'
    const entry = rows[3]!.event
    if (entry.kind !== 'tool-result') throw new Error('expected tool result')
    const block = entry.message.content[0]!
    if (block.type !== 'tool-result') throw new Error('expected result block')
    expect(block.content[0]).toBe(entry.result.content[0])
    expect(Object.isFrozen(entry.result.content[0])).toBe(true)
    expect(JSON.stringify(history.entries().map(row => row.event))).toBe(expected)
    expect(JSON.stringify(history.snapshot().entries.map(row => row.event))).toBe(expected)
    expect(history.entries()[3]).toBe(rows[3])
    expect(() => history.append(events[2]!)).toThrow("duplicate tool-call event id 'chart'")
  })
})

describe('history graph capture', () => {
  it('retains aliases across small and overflow capture worklists', () => {
    const items = Array.from({ length: 40 }, (_, index) => ({ index }))
    const message = { ...createTextMessage('aliases'), items: [...items, items[0], items[39]] }
    const { event } = new History().append({ kind: 'user', message })
    if (event.kind !== 'user') throw new Error('expected user')
    const stored = (event.message as typeof message).items
    expect(stored[40]).toBe(stored[0])
    expect(stored[41]).toBe(stored[39])
    expect(stored[41]).not.toBe(items[39])
    expect(Object.isFrozen(stored[41])).toBe(true)
  })

  it('defers accessor reads to the intrinsic clone and preserves unusual own keys', () => {
    const h = new History()
    let reads = 0
    const shared = { id: 4 }
    const extension = { a: shared, b: shared, get value() { reads++; return 'first' } }
    const message = { ...createTextMessage('test'), extension, ['__proto__']: 'own' }
    const stored = h.append({ kind: 'user', message })
    expect(reads).toBe(1)
    if (stored.event.kind !== 'user') throw new Error('expected user')
    const result = stored.event.message as typeof message
    expect(Object.getOwnPropertyDescriptor(result, '__proto__')?.value).toBe('own')
    expect(result.extension.a).toBe(result.extension.b)
    expect(result.extension.a).not.toBe(shared)
    expect(result.extension.value).toBe('first')
    expect(Object.isFrozen(result.extension.a)).toBe(true)
  })

  it('preserves hidden properties, proxy rejection and failed-write isolation like structuredClone', () => {
    const h = new History()
    const message = { ...createTextMessage('test'), extension: { value: 1 } }
    let hidden = 0
    Object.defineProperty(message, 'hidden', { get() { hidden++; return 'ignored' } })
    expect(() => h.append({ kind: 'user', message: new Proxy(message, {}) })).toThrow()
    expect(h.entries()).toHaveLength(0)
    const row = h.append({ kind: 'user', message })
    if (row.event.kind !== 'user') throw new Error('expected user')
    expect(row.seq).toBe(1)
    expect(Object.hasOwn(row.event.message, 'hidden')).toBe(false)
    expect(hidden).toBe(0)
    message.extension.value = 2
    expect(row.event.message).toMatchObject({ extension: { value: 1 } })
  })
})

it.each([1, 2])('preserves the exact byte budget after materializing %i compact rows', count => {
  const events = [user('á🪴'), user('two'), user('last')].slice(0, count + 1)
  const sizes = events.map((event, i) => new TextEncoder().encode(
    JSON.stringify({ seq: i + 1, event, surfaceOp: 'append' }),
  ).byteLength)
  const maxBytes = sizes.reduce((sum, size) => sum + size, 0)
  for (const limit of [maxBytes, maxBytes - 1]) {
    const history = new History({ maxEntryBytes: Math.max(...sizes), maxBytes: limit })
    for (const event of events.slice(0, count)) history.append(event)
    expect(history.snapshot().entries).toHaveLength(count)
    const append = () => history.append(events[count]!)
    if (limit === maxBytes) expect(append().seq).toBe(count + 1)
    else expect(append).toThrow(`history reached its ${limit}-byte limit`)
  }
})
