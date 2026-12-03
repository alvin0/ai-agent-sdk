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
    history.append(start('sparse'))
    expect(() => history.append(summary('sparse', targets)))
      .toThrow(/shadowedSeqs references non-visible message undefined/)
    expect(history.append(summary('sparse', [seed.seq, replacement.seq])).seq).toBe(4)
    expect(history.append(completed('sparse')).seq).toBe(5)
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
