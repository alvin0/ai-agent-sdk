import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { normalizeToolPairing } from '../../packages/core/src/agent/history/normalize.ts'
import { createMessage, createToolResultMessage, type Message } from '../../packages/core/src/message/index.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'

function assistant(...ids: string[]) {
  return createMessage({
    role: 'assistant',
    source: { kind: 'model', provider: 'fixture', model: 'offline' },
    content: ids.map(id => ({ type: 'tool-call', id: ToolCallId(id), name: 'read', arguments: '{}' })),
  })
}

function result(id: string) {
  return createToolResultMessage({
    callId: ToolCallId(id), isError: false, content: [{ type: 'text', text: 'value' }],
  })
}

it('keeps immutable history identities and plans repairs without mutating the log', () => {
  const history = new History()
  const first = history.append({ kind: 'user', message: result('early') })
  const owner = history.append({ kind: 'assistant', message: assistant('early', 'settled', 'lost-\ud800') })
  const settled = history.append({ kind: 'user', message: result('settled') })
  const messages = history.messages()
  const normalized = normalizeToolPairing(messages)
  expect(normalized).toEqual(normalizeToolPairing([...messages]))
  expect(normalized.map(message => message.id)).toEqual([
    messages[1]?.id, `synthetic-tool-result:${messages[1]?.id}:early`,
    `synthetic-tool-result:${messages[1]?.id}:lost-\ud800`, messages[2]?.id,
  ])
  expect(normalized[0]).toBe(messages[1])
  expect(normalized[3]).toBe(messages[2])
  expect(Object.isFrozen(normalized)).toBe(true)
  expect(history.entries()).toEqual([first, owner, settled])
})

function observeMessage(message: Message, key: string, reads: string[]): Message {
  return Object.freeze({
    ...message,
    get content() { reads.push(`${key}:content`); return message.content },
    get role() { reads.push(`${key}:role`); return message.role },
    get source() { reads.push(`${key}:source`); return message.source },
  })
}

it('preserves original identity and two-pass getter order for external hook snapshots', () => {
  const reads: string[] = []
  const call = observeMessage(assistant('matched'), 'call', reads)
  const settled = observeMessage(result('matched'), 'result', reads)
  const hookSnapshot = Object.freeze([call, settled])
  const normalized = normalizeToolPairing(hookSnapshot)
  expect(normalized[0]).toBe(call)
  expect(normalized[1]).toBe(settled)
  expect(reads).toEqual([
    'call:content', 'result:content',
    'call:source', 'call:role', 'call:content', 'result:source', 'result:source', 'result:role',
  ])
})
