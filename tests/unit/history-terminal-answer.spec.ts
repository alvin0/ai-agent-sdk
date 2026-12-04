import { describe, expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import type { HistoryEntry, HistoryEvent } from '../../packages/core/src/agent/history/types.ts'
import { bindQueuedInput } from '../../packages/core/src/agent/loop/turn/model-request-boundary.ts'
import { hasUnansweredUserInput } from '../../packages/core/src/agent/loop/turn/terminal-answer.ts'
import { taskChangedSince } from '../../packages/core/src/agent/mode/support/marker.ts'
import { getPersistentRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { createMessage, createTextMessage, createUserMessage } from '../../packages/core/src/message/index.ts'

const delegated = {
  kind: 'agent-message', teamId: 'team', messageId: 'm', sender: 'lead', senderAgentId: 'lead',
} as const

function user(text = 'user input'): Extract<HistoryEvent, { kind: 'user' }> {
  return { kind: 'user', message: createTextMessage(text) }
}

function assistant(): Extract<HistoryEvent, { kind: 'assistant' }> {
  return { kind: 'assistant', message: createMessage({ role: 'user', source: { kind: 'user' }, content: [] }) }
}

function notice(): Extract<HistoryEvent, { kind: 'user' }> {
  return { kind: 'user', message: createUserMessage({ source: { kind: 'app', producer: 'notice' }, content: [] }) }
}

function longUnansweredHistory(): History {
  const history = new History()
  history.appendBatch([...Array.from({ length: 64 }, () => ({ event: notice() })),
    { event: assistant() }, { event: user() }])
  return history
}

describe('terminal unanswered user input', () => {
  it('checks pending input before reading history and does not deliver it', () => {
    const history = new History()
    const sentinel = new Error('history was read')
    let pending = true
    const calls: string[] = []
    Object.defineProperty(history, 'entries', { get() {
      calls.push('entries')
      throw sentinel
    } })
    bindQueuedInput(history, () => { calls.push('deliver'); return true }, () => {
      calls.push('pending')
      return pending
    })

    expect(hasUnansweredUserInput(history)).toBe(true)
    expect(calls).toEqual(['pending'])
    pending = false
    expect(() => hasUnansweredUserInput(history)).toThrow(sentinel)
    expect(calls).toEqual(['pending', 'pending', 'entries'])
  })

  it.each([
    { kind: 'app', producer: 'managed-team' },
    delegated,
    { kind: 'a2a-message', contextId: 'context', messageId: 'm' },
  ] as const)('ignores user events attributed to $kind', source => {
    const history = new History()
    history.append(user())
    history.append(assistant())
    history.append({ kind: 'user', message: createUserMessage({ source, content: [] }) })
    expect(hasUnansweredUserInput(history)).toBe(false)
  })

  it('uses raw user and assistant events across replacements and snapshot restore', () => {
    const history = new History()
    expect(hasUnansweredUserInput(history)).toBe(false)
    history.append(user('initial request'))
    history.append(assistant())
    const late = history.append({ kind: 'user',
      message: createMessage({ role: 'assistant', source: { kind: 'user' }, content: [] }) })
    history.append(notice(), { op: 'replace', from: late.seq, to: late.seq })
    expect(history.surface().map(entry => entry.seq)).not.toContain(late.seq)
    const restored = History.fromSnapshot(history.snapshot())
    for (const copy of [history, restored]) {
      expect(hasUnansweredUserInput(copy)).toBe(true)
      const answer = copy.append(assistant())
      copy.append(notice(), { op: 'replace', from: answer.seq, to: answer.seq })
      expect(copy.surface().map(entry => entry.seq)).not.toContain(answer.seq)
      expect(hasUnansweredUserInput(copy)).toBe(false)
    }
  })

  it('compares the stored seq of each last physical match after reentrant writes', () => {
    const history = new History()
    history.appendBatch(Array.from({ length: 40 }, () => ({ event: notice() })))
    const message = user('outer user').message
    let reentered = false
    history.append({ kind: 'user', get message() {
      if (!reentered) {
        reentered = true
        history.appendBatch([{ event: assistant() }, { event: user('inner user') }])
      }
      return message
    } })
    expect(history.entries().slice(-3).map(entry => entry.seq)).toEqual([41, 42, 41])
    expect(hasUnansweredUserInput(history)).toBe(false)
    history.append(user('next user'))
    expect(hasUnansweredUserInput(history)).toBe(true)
  })

  it('uses overridden entries and preserves findLast receiver and match order', () => {
    const history = new History()
    const stored = history.append(assistant())
    const returned: HistoryEntry[] = [
      { seq: 40, event: user(), surfaceOp: 'append' }, { ...stored, seq: 5 },
    ]
    let reads = 0
    let queries = 0
    Object.defineProperty(history, 'entries', { get() {
      reads++
      return () => returned
    } })
    Object.defineProperty(returned, 'findLast', {
      value(this: HistoryEntry[], predicate: Parameters<HistoryEntry[]['findLast']>[0]) {
        queries++
        expect(this).toBe(returned)
        return Array.prototype.findLast.call(this, predicate)
      },
    })
    expect(hasUnansweredUserInput(history)).toBe(true)
    expect(reads).toBe(1)
    expect(queries).toBe(2)
  })

  it('honors an overridden Array.prototype.findLast on an otherwise indexable history', () => {
    const history = longUnansweredHistory()
    const first = history.entries()[0]
    const prototype = Array.prototype
    const findLast = Object.getOwnPropertyDescriptor(prototype, 'findLast')!
    let overriddenCalls = 0
    let unanswered: boolean
    Object.defineProperty(prototype, 'findLast', { ...findLast,
      value(this: unknown[], predicate: Parameters<HistoryEntry[]['findLast']>[0], thisArg: unknown) {
        if (this[0] !== first) return Reflect.apply(findLast.value, this, [predicate, thisArg])
        overriddenCalls++
        return undefined
      },
    })
    try {
      unanswered = hasUnansweredUserInput(history)
    } finally {
      Object.defineProperty(prototype, 'findLast', findLast)
    }
    expect(unanswered).toBe(false)
    expect(overriddenCalls).toBe(2)
    expect(hasUnansweredUserInput(history)).toBe(true)
  })

  it.each(['append', 'restore'] as const)('preserves a live source kind from the host clone on %s', operation => {
    const initial = new History()
    const event = user()
    if (operation === 'restore') initial.append(event)
    const snapshot = initial.snapshot()
    const clone = globalThis.structuredClone
    let kind = 'user'
    let history = initial
    globalThis.structuredClone = (value, options) => {
      const result = clone(value, options)
      const entry = (Array.isArray(result) ? result[0] : result) as HistoryEntry | undefined
      if (entry?.event?.kind === 'user') {
        Object.defineProperty(entry.event.message.source, 'kind', { enumerable: true, get: () => kind })
      }
      return result
    }
    try {
      if (operation === 'restore') history = History.fromSnapshot(snapshot)
      else history.append(event)
    } finally {
      globalThis.structuredClone = clone
    }
    expect(hasUnansweredUserInput(history)).toBe(true)
    kind = 'app'
    expect(hasUnansweredUserInput(history)).toBe(false)
  })
})

describe('optional Rust terminal input index', () => {
  it('synchronizes a long raw history and reuses the terminal input state', () => {
    const prototype: object | undefined = getPersistentRustRuntime()?.HistoryIndex.prototype
    if (prototype === undefined) return
    const range = Object.getOwnPropertyDescriptor(prototype, 'recordTerminalInputRange')
    const query = Object.getOwnPropertyDescriptor(prototype, 'terminalInputState')
    if (typeof range?.value !== 'function' || typeof query?.value !== 'function') return

    const rangeStates: number[] = []
    const queryStates: number[] = []
    Object.defineProperty(prototype, 'recordTerminalInputRange', { ...range,
      value(this: object, start: number, codes: string, completePrefix: boolean) {
        const result = Reflect.apply(range.value, this, [start, codes, completePrefix]) as number
        rangeStates.push(result)
        return result
      },
    })
    Object.defineProperty(prototype, 'terminalInputState', { ...query, value(this: object, completePrefix: boolean) {
      const result = Reflect.apply(query.value, this, [completePrefix]) as number
      queryStates.push(result)
      return result
    } })
    try {
      const history = longUnansweredHistory()
      expect(rangeStates).toEqual([])
      expect(hasUnansweredUserInput(history)).toBe(true)
      expect(rangeStates.at(-1)).toBe(2)
      const ranges = rangeStates.length
      const queries = queryStates.length
      expect(hasUnansweredUserInput(history)).toBe(true)
      expect(rangeStates).toHaveLength(ranges)
      expect(queryStates.slice(queries)).toEqual([2])
      history.append(assistant())
      expect(hasUnansweredUserInput(history)).toBe(false)
      expect(rangeStates.at(-1)).toBe(1)
    } finally {
      Object.defineProperty(prototype, 'recordTerminalInputRange', range)
      Object.defineProperty(prototype, 'terminalInputState', query)
    }
  })

  it('reuses the terminal window for steering while preserving delegated tasks', () => {
    const prototype: object | undefined = getPersistentRustRuntime()?.HistoryIndex.prototype
    if (prototype === undefined) return
    const terminalRange = Object.getOwnPropertyDescriptor(prototype, 'recordTerminalInputRange')
    const taskRange = Object.getOwnPropertyDescriptor(prototype, 'recordUserInputRange')
    const taskQuery = Object.getOwnPropertyDescriptor(prototype, 'taskChangedSince')
    if (typeof terminalRange?.value !== 'function' || typeof taskRange?.value !== 'function'
      || typeof taskQuery?.value !== 'function') return

    let rangeCalls = 0
    const queryCutoffs: number[] = []
    Object.defineProperty(prototype, 'recordUserInputRange', { ...taskRange,
      value(this: object, ...args: unknown[]) {
        rangeCalls++
        return Reflect.apply(taskRange.value, this, args)
      },
    })
    Object.defineProperty(prototype, 'taskChangedSince', { ...taskQuery, value(this: object, cutoff: number) {
      queryCutoffs.push(cutoff)
      return Reflect.apply(taskQuery.value, this, [cutoff])
    } })
    try {
      const history = longUnansweredHistory()
      expect(hasUnansweredUserInput(history)).toBe(true)
      const userPosition = history.entries().length - 1
      expect(taskChangedSince(history, userPosition)).toBe(true)
      const answer = history.append(assistant())
      history.append({ kind: 'user', message: createUserMessage({ source: delegated, content: [] }) })
      expect(hasUnansweredUserInput(history)).toBe(false)
      expect(taskChangedSince(history, answer.seq)).toBe(true)
      expect(rangeCalls).toBe(0)
      expect(queryCutoffs).toEqual([userPosition, answer.seq])
    } finally {
      Object.defineProperty(prototype, 'recordUserInputRange', taskRange)
      Object.defineProperty(prototype, 'taskChangedSince', taskQuery)
    }
  })

  it.each([
    ['recordTerminalInputRange', 'terminalInputState'], ['terminalInputState', 'recordTerminalInputRange'],
  ] as const)('falls back when the carrier lacks %s', (missing, remaining) => {
    const prototype: object | undefined = getPersistentRustRuntime()?.HistoryIndex.prototype
    if (prototype === undefined) return
    const absent = Object.getOwnPropertyDescriptor(prototype, missing)
    const present = Object.getOwnPropertyDescriptor(prototype, remaining)
    if (typeof absent?.value !== 'function' || typeof present?.value !== 'function') return

    let remainingCalls = 0
    Object.defineProperty(prototype, missing, { ...absent, value: undefined })
    Object.defineProperty(prototype, remaining, { ...present, value() {
      remainingCalls++
      throw new Error('a partial terminal index must not be used')
    } })
    try {
      const history = longUnansweredHistory()
      expect(hasUnansweredUserInput(history)).toBe(true)
      history.append(assistant())
      expect(hasUnansweredUserInput(history)).toBe(false)
      expect(remainingCalls).toBe(0)
    } finally {
      Object.defineProperty(prototype, missing, absent)
      Object.defineProperty(prototype, remaining, present)
    }
  })
})
