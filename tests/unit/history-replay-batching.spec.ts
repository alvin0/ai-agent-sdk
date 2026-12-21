import { describe, expect, it, vi } from 'vitest'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { projectHistorySurface, projectMessages, type HistoryEntry } from '@alvin0/ai-agent-sdk-core/agent'

import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'

describe('batched history replay', () => {
  it('keeps message identity and signed sequence values across sparse replacements', () => {
    const summary = createTextMessage('Summary')
    const tail = createTextMessage('Tail')
    const rows: HistoryEntry[] = [
      { seq: 10, event: { kind: 'user', message: createTextMessage('Finding A') }, surfaceOp: 'append' },
      { seq: 50, event: { kind: 'user', message: createTextMessage('Finding B') }, surfaceOp: 'append' },
      { seq: 25, event: { kind: 'user', message: createTextMessage('Finding C') }, surfaceOp: 'append' },
      { seq: 77, event: { kind: 'user', message: summary },
        surfaceOp: { op: 'replace', from: 10, to: 25, targets: [25, 10, 25] } },
      { seq: -0, event: { kind: 'user', message: tail }, surfaceOp: 'append' },
    ]
    const nodes = projectHistorySurface(rows)
    expect(nodes.map(node => node.seq)).toEqual([77, 50, -0])
    expect(nodes[0]?.message).toBe(summary)
    expect(nodes.at(-1)?.message).toBe(tail)
    expect(Object.isFrozen(nodes)).toBe(true)
    expect(nodes.every(Object.isFrozen)).toBe(true)
    const messages = projectMessages(rows)
    expect(messages.at(-1)).toBe(tail)
    expect(Object.isFrozen(messages)).toBe(true)
  })

  it.each([1, 128, 4096])('uses one binding entry for a %i-row projection', count => {
    const runtime = requireRustRuntime()
    const binding = runtime.projectHistoryReplayText === undefined ? 'projectHistoryReplay' : 'projectHistoryReplayText'
    const replay = vi.spyOn(runtime, binding)
    const legacy = vi.spyOn(runtime, 'coreJsGlue')
    try {
      const message = createTextMessage('Finding')
      const rows: HistoryEntry[] = Array.from({ length: count }, (_, index) => ({
        seq: index + 1, event: { kind: 'user', message }, surfaceOp: 'append',
      }))
      legacy.mockClear()
      const projected = projectHistorySurface(rows)
      expect(projected).toHaveLength(count)
      expect(projected.at(-1)?.message).toBe(message)
      expect(replay).toHaveBeenCalledTimes(1)
      expect(legacy).not.toHaveBeenCalled()
    } finally {
      legacy.mockRestore()
      replay.mockRestore()
    }
  })

  it('rejects a nonfinite sequence before reading subsequent entries', () => {
    const event = { kind: 'user' as const, message: createTextMessage('Finding') }
    const rows: HistoryEntry[] = [
      { seq: Infinity, event, surfaceOp: 'append' },
      { seq: 42, get event(): never { throw new Error('Read a later row') }, surfaceOp: 'append' },
    ]
    expect(() => projectHistorySurface(rows)).toThrow(new TypeError('invalid type: null, expected f64'))
  })
})

it.each([65536, 65537])('preserves slots on either side of the 16-bit reply limit (%i entries)', count => {
  const value = createTextMessage('Body')
  const tail = createTextMessage('Last')
  const entries = Array.from({ length: count }, (_, index): HistoryEntry => ({
    seq: index + 1, surfaceOp: 'append',
    event: { kind: 'user', message: index === count - 1 ? tail : value },
  }))
  const projected = projectMessages(entries)
  expect(projected).toHaveLength(count)
  expect(projected.at(-1)).toBe(tail)
  expect(projected[0xd800]).toBe(value)
})

it('retains original indexes across counted runs interrupted by sparse and signed sequences', () => {
  const message = createTextMessage('row')
  const rows: HistoryEntry[] = Array.from({ length: 1_026 }, (_, index) => ({
    seq: index === 256 ? -0 : index === 768 ? -7 : index + 1,
    event: { kind: 'user', message }, surfaceOp: 'append',
  }))
  const actual = projectHistorySurface(rows)
  expect(actual.map(entry => entry.seq)).toEqual(rows.map(entry => entry.seq))
  expect(actual.every(entry => entry.message === message)).toBe(true)
})

it('replays current inputs even after the same array has published frozen wrappers', () => {
  const message = createTextMessage('original')
  const second = createTextMessage('updated')
  const rows: HistoryEntry[] = [{ seq: 0, event: { kind: 'user', message }, surfaceOp: 'append' }]
  const original = projectHistorySurface(rows)
  for (let i = 0; i < 3; i++) expect(projectHistorySurface(rows)).toEqual(original)
  rows[0] = { ...rows[0]!, seq: -0 }
  expect(projectHistorySurface(rows)[0]?.seq).toBe(-0)
  rows[0] = { seq: 0, event: { kind: 'assistant', message: second }, surfaceOp: 'append' }
  expect(projectHistorySurface(rows)[0]?.message).toBe(second)
  rows.push({ seq: 2, event: { kind: 'user', message }, surfaceOp: { op: 'replace', from: 0, to: 0 } })
  expect(projectHistorySurface(rows)).toEqual([{ seq: 2, message }])
  expect(original).toEqual([{ seq: 0, message }])
})

it('reads replay getters in order and propagates the exact thrown value', () => {
  const log: string[] = []
  const thrown = Symbol('sequence')
  const message = createTextMessage('snapshot')
  const entry: HistoryEntry = {
    get surfaceOp() { log.push('op'); return 'append' as const },
    get event() {
      log.push('event')
      return {
        get kind() { log.push('kind'); return 'user' as const },
        get message() { log.push('message'); return message },
      }
    },
    get seq(): never { log.push('seq'); throw thrown },
  }
  let failure: unknown
  try { projectHistorySurface([entry, entry]) } catch (error) { failure = error }
  expect(failure).toBe(thrown)
  expect(log).toEqual(['op', 'event', 'kind', 'message', 'seq'])
})
