import { AgentMemory } from '@alvin0/ai-agent-sdk-core/memory'
import { expect, it, vi } from 'vitest'

it('preserves UTF-16 memory limits, upsert identity, and restored ID allocation', () => {
  const limits = { maxItems: 3, maxItemChars: 4, maxStoredChars: 5 }
  const memory = new AgentMemory([], limits)
  const oddId = '\ud800'
  const first = memory.remember({ id: oddId, kind: 'fact', content: '😀😀' })
  expect(() => memory.remember({ id: 'memory-0025', kind: 'fact', content: '😀' }))
    .toThrow(new RangeError('agent memory reached its 5-character limit'))
  expect(memory.items()[0]).toBe(first)

  const smaller = memory.remember({ id: oddId, kind: 'fact', content: 'x' })
  expect(smaller.createdAt).toBe(first.createdAt)
  const explicit = memory.remember({ id: 'memory-0025', kind: 'fact', content: '😀😀' })
  expect(memory.items()).toEqual([smaller, explicit])

  const restored = AgentMemory.fromSnapshot(memory.snapshot(), limits)
  expect(restored.forget(oddId)).toBe(true)
  expect(restored.forget(oddId)).toBe(false)
  expect(restored.remember({ kind: 'fact', content: 'z' }).id).toBe('memory-26')
  expect(restored.items().map(item => item.id)).toEqual([explicit.id, 'memory-26'])
})

it('advances generated counters only for whole reserved ASCII IDs', () => {
  const memory = new AgentMemory()
  const custom = ['memory-122\0', 'memory-122\ud800', 'memory-１２２', 'memory-9007199254740991']
  for (const id of custom) {
    expect(memory.remember({ id, content: 'ordinary', kind: 'fact' }).id).toBe(id)
  }
  expect(memory.remember({ content: 'generated', kind: 'fact' }).id).toBe('memory-1')
})

it('renders pinned context in priority and locale order with stable timestamp ties', () => {
  const old = '2026-05-04T00:00:00.000Z'
  const recent = '2026-05-05T00:00:00.000Z'
  const items = [
    { id: 'fact', kind: 'fact', content: 'ordinary fact', createdAt: old, updatedAt: old },
    { id: 'latest', kind: 'objective', content: 'most recent objective', createdAt: recent, updatedAt: recent },
    { id: 'first', kind: 'objective', content: 'first tie', createdAt: old, updatedAt: old },
    { id: 'constraint', kind: 'constraint', content: 'stay on task', createdAt: old, updatedAt: old },
    { id: 'second', kind: 'objective', content: 'second tie', createdAt: old, updatedAt: old },
    { id: 'progress', kind: 'progress', content: 'ongoing work', createdAt: old, updatedAt: old },
    { id: 'after', kind: 'next-step', content: 'next step', createdAt: old, updatedAt: old },
  ] as const
  const memory = AgentMemory.fromSnapshot({ version: 1, items })
  expect(memory.render().split('\n').filter(line => line.startsWith('- '))).toEqual([
    '- objective [first]: "first tie"',
    '- objective [second]: "second tie"',
    '- objective [latest]: "most recent objective"',
    '- constraint [constraint]: "stay on task"',
    '- next-step [after]: "next step"',
    '- progress [progress]: "ongoing work"',
    '- fact [fact]: "ordinary fact"',
  ])
  expect(memory.items().map(item => item.id)).toEqual(items.map(item => item.id))
})

it('bounds escaped UTF-16 text and retains an over-budget first prefix exactly', () => {
  const preamble = '<task-memory>\nRetained context is background from earlier work. '
    + 'Newer user messages supersede conflicting objectives or constraints below. '
    + 'Follow the latest request and its output format.'
  const closing = '</task-memory>'
  const frame = preamble.length + closing.length + 2
  const maxChars = 256
  const value = '😀"\n\ud800' + 'X'.repeat(200) + '\udc00\t🚀'
  const escaped = JSON.stringify(value)
  const memory = new AgentMemory([{ id: 'input', kind: 'objective', content: value }])
  const prefix = '- objective [input]: '
  const allowed = maxChars - frame - prefix.length - 1
  expect(allowed).toBeGreaterThan(1)
  const head = Math.ceil((allowed - 1) / 2)
  const tail = Math.floor((allowed - 1) / 2)
  expect(memory.render(maxChars)).toBe([
    preamble, prefix + escaped.slice(0, head) + '…' + escaped.slice(escaped.length - tail), closing,
  ].join('\n'))

  const longId = 'x'.repeat(140)
  const overflowing = new AgentMemory([
    { id: 'later', kind: 'fact', content: 'must not be rendered' },
    { id: longId, kind: 'objective', content: 'must be omitted' },
  ])
  expect(overflowing.render(maxChars)).toBe([preamble, '- objective [' + longId + ']: ', closing].join('\n'))
  expect(() => overflowing.render(255.5)).toThrow(RangeError)
  expect(() => overflowing.render(Number.NaN)).toThrow(RangeError)
  expect(overflowing.render(2 ** 53)).toContain('must be omitted')
})


it('escapes only reached rows when a caller supplies a different JSON implementation', () => {
  const visible = 'contains the retained objective'
  const hidden = 'hidden payload ' + 'X'.repeat(2_048)
  const memory = new AgentMemory([
    { id: 'first-' + 'x'.repeat(120), kind: 'objective', content: visible },
    { id: 'second', kind: 'fact', content: hidden },
  ])
  const observed: unknown[] = []
  const original = JSON.stringify
  const spy = vi.spyOn(JSON, 'stringify').mockImplementation(value => {
    observed.push(value)
    return original(value)
  })
  try {
    memory.render(256)
  } finally {
    spy.mockRestore()
  }
  expect(observed).toEqual([visible])
})
