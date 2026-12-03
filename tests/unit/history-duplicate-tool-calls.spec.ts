import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { dropDuplicateToolCalls } from '../../packages/core/src/agent/loop/turn/content.ts'
import { createMessage, createTextMessage, type ContentBlock } from '../../packages/core/src/message/index.ts'
import { ToolCallId } from '../../packages/core/src/primitives/brand.ts'

function call(id: string): Extract<ContentBlock, { type: 'tool-call' }> {
  return { type: 'tool-call', id: ToolCallId(id), name: 'fixture', arguments: '{}' }
}

function assistant(blocks: readonly ContentBlock[]) {
  const message = createMessage({ role: 'assistant', source: { kind: 'app', producer: 'fixture' }, content: blocks })
  return { kind: 'assistant', message } as const
}

it('deduplicates exact top-level assistant IDs over the entire committed log and after restore', () => {
  const history = new History()
  const replaced = history.append(assistant([call('\ud800')]))
  history.append({ kind: 'user', message: createMessage({
    role: 'user', source: { kind: 'app', producer: 'fixture' }, content: [call('user-only')],
  }) })
  history.append({ kind: 'tool-call', callId: ToolCallId('event-only'), name: 'fixture', rawArguments: '{}' })
  history.append({ kind: 'user', message: createTextMessage('replacement') },
    { op: 'replace', from: replaced.seq, to: replaced.seq, targets: [replaced.seq] })
  for (const current of [history, History.fromSnapshot(history.snapshot())]) {
    const blocks = [call('\ufffd'), call('user-only'), call('event-only'), call('\ud800'), call('user-only')]
    const result = dropDuplicateToolCalls(blocks, current)
    expect(result.blocks).toEqual(blocks.slice(0, 3))
    expect(result.dropped).toEqual(['\ud800', 'user-only'])
  }
})

it('keeps the exact input array when none are dropped, including an invalid incoming ID', () => {
  const history = new History()
  const invalid = { ...call('ignored'), id: 3 } as unknown as ContentBlock
  const blocks = Object.freeze([invalid, call('fresh')])
  const result = dropDuplicateToolCalls(blocks, history)
  expect(result.blocks).toBe(blocks)
  expect(result.dropped).toEqual([])
})

it('never indexes a candidate from a failed append batch', () => {
  const history = new History()
  const event = assistant([call('rejected')])
  expect(() => history.appendBatch([{ event }, { event }])).toThrow(/duplicate message id/)
  const blocks = [call('rejected')]
  expect(dropDuplicateToolCalls(blocks, history).blocks).toBe(blocks)
})

it('pins the history prefix during reentrant input access and retains the original getter sequence', () => {
  const history = new History()
  history.append(assistant([call('seed')]))
  let reads = 0
  const block = {
    ...call('late'),
    get id() {
      if (++reads === 1) history.append(assistant([call('late')]))
      return ToolCallId('late')
    },
  }
  const blocks = [block]
  expect(dropDuplicateToolCalls(blocks, history).blocks).toBe(blocks)
  expect(reads).toBe(3)
  expect(dropDuplicateToolCalls([call('late')], history).dropped).toEqual(['late'])
  const ids = ['seed', 'seed', 'reported-by-third-getter']
  const duplicate = { ...call('seed'), get id() { return ToolCallId(ids.shift()!) } }
  expect(dropDuplicateToolCalls([duplicate], history).dropped).toEqual(['reported-by-third-getter'])
  expect(ids).toEqual([])
})

it('honors an overridden history view', () => {
  const view = new History()
  view.append(assistant([call('visible-in-override')]))
  class CustomHistory extends History {
    override entries(): ReturnType<History['entries']> { return view.entries() }
  }
  const history = new CustomHistory()
  history.append(assistant([call('real-entry')]))
  const blocks = [call('real-entry'), call('visible-in-override')]
  expect(dropDuplicateToolCalls(blocks, history)).toEqual({ blocks: [blocks[0]], dropped: ['visible-in-override'] })
})
