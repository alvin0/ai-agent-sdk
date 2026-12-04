import { describe, expect, it } from 'vitest'
import {
  createTextMessage as publicTextMessage, createUserMessage as publicUserMessage, ModelAdapter, ModelRegistry,
} from '@alvin0/ai-agent-sdk-core'
import { History as PublicHistory, runAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { History } from '../../packages/core/src/agent/history/history.ts'
import type { HistoryEntry, HistoryEvent } from '../../packages/core/src/agent/history/types.ts'
import { taskChangedSince } from '../../packages/core/src/agent/mode/support/marker.ts'
import { getPersistentRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import {
  createMessage, createTextMessage, createUserMessage, type MessageSource,
} from '../../packages/core/src/message/index.ts'

const delegated = {
  kind: 'agent-message', teamId: 'team', messageId: 'delegate', sender: 'lead', senderAgentId: 'lead',
} as const
const a2a = { kind: 'a2a-message', contextId: 'context', messageId: 'peer' } as const
const internalNotice = {
  source: { kind: 'app', producer: 'managed-team' }, content: [{ type: 'text', text: 'Internal notice' }],
} as const

function user(text: string): Extract<HistoryEvent, { kind: 'user' }> {
  return { kind: 'user', message: createTextMessage(text) }
}

function notice(): Extract<HistoryEvent, { kind: 'user' }> {
  return { kind: 'user', message: createUserMessage(internalNotice) }
}

describe('raw task input history', () => {
  it.each([{ kind: 'user' } as const, delegated, a2a])('counts a user event sourced from $kind', source => {
    const history = new History()
    const entry = history.append({ kind: 'user', message: createMessage({ role: 'assistant', source, content: [] }) })
    history.append({ kind: 'assistant', message: createUserMessage({ source, content: [] }) })
    history.append(notice())
    expect(taskChangedSince(history, entry.seq - 1)).toBe(true)
    expect(taskChangedSince(history, entry.seq)).toBe(false)
  })

  it('ignores third-party source kinds which only resemble delegated tasks', () => {
    const history = new History()
    const source = { ...delegated, kind: 'agent-message-extension' } as unknown as MessageSource
    history.append({ kind: 'user', message: createUserMessage({ source, content: [] }) })
    expect(taskChangedSince(history, undefined)).toBe(false)
  })

  it('preserves the live predicate when a raw source inherits its kind', () => {
    const prototype = Object.prototype
    const previous = Object.getOwnPropertyDescriptor(prototype, 'kind')
    const history = new History()
    const message = { ...createTextMessage('source kind is inherited'), source: {} as { kind: 'user' } }
    const observed = []
    try {
      Object.defineProperty(prototype, 'kind', { value: 'user', configurable: true, writable: true })
      history.append({ kind: 'user', message })
      observed.push(taskChangedSince(history, 0))
      Object.defineProperty(prototype, 'kind', { value: 'catalog-extension', configurable: true, writable: true })
      observed.push(taskChangedSince(history, 0))
    } finally {
      if (previous === undefined) Reflect.deleteProperty(prototype, 'kind')
      else Object.defineProperty(prototype, 'kind', previous)
    }
    expect(observed).toEqual([true, false])
  })

  it.each(['append', 'restore'] as const)('preserves the live kind after a host clone override on %s', operation => {
    const original = new History()
    const event = user('task cloned by the host')
    if (operation === 'restore') original.append(event)
    const snapshot = original.snapshot()
    const clone = globalThis.structuredClone
    let kind = 'user'
    let history = original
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
    expect(taskChangedSince(history, 0)).toBe(true)
    kind = 'app'
    expect(taskChangedSince(history, 0)).toBe(false)
  })

  it('sees a replaced raw task in the original and restored history', () => {
    const history = new History()
    history.append(notice())
    const task = history.append(user('hidden task'))
    const replacement = history.append(notice(), { op: 'replace', from: task.seq, to: task.seq })
    expect(history.surface().map(entry => entry.seq)).toEqual([1, replacement.seq])
    const restored = History.fromSnapshot(history.snapshot())
    for (const copy of [history, restored]) {
      for (const [position, expected] of [
        [undefined, true], [0, true], [1.9, true], [2, false], [20, false],
        [-1, false], [-2, true], [NaN, true], [Infinity, false], [-Infinity, true],
      ] as const) expect(taskChangedSince(copy, position)).toBe(expected)
      const newTask = copy.append(user('next task'))
      expect(taskChangedSince(copy, replacement.seq)).toBe(true)
      expect(taskChangedSince(copy, newTask.seq)).toBe(false)
    }
  })

  it('updates only after a history write commits', () => {
    const history = new History({ maxEntries: 3 })
    const initial = history.append(notice())
    expect(() => history.append(user('invalid replacement'), { op: 'replace', from: 99, to: 99 })).toThrow()
    expect(() => history.appendBatch([{ event: user('rolled back') }, { event: initial.event }]))
      .toThrow(/duplicate message id/)
    expect(history.entries()).toEqual([initial])
    expect(taskChangedSince(history, initial.seq)).toBe(false)
    const accepted = history.appendBatch([{ event: user('committed') }, { event: notice() }])
    expect(taskChangedSince(history, initial.seq)).toBe(true)
    expect(taskChangedSince(history, accepted[0]!.seq)).toBe(false)
    expect(() => history.append(user('past limit'))).toThrow(/3-entry limit/)
    expect(taskChangedSince(history, accepted[0]!.seq)).toBe(false)
  })

  it('uses physical positions when a reentrant append shares the outer sequence number', () => {
    const history = new History()
    const message = user('outer task').message
    const inner = notice()
    let reentered = false
    history.append({ kind: 'user', get message() {
      if (!reentered) {
        reentered = true
        history.append(inner)
      }
      return message
    } })
    expect(history.entries().map(entry => entry.seq)).toEqual([1, 1])
    expect(taskChangedSince(history, 1)).toBe(true)
    expect(taskChangedSince(history, 2)).toBe(false)
  })

  it('does not expose a qualifying entry while it is being frozen for admission', () => {
    const history = new History()
    history.append(notice())
    const event = user('not committed yet')
    const freeze = Object.freeze
    const observed: boolean[] = []
    Object.freeze = ((value: unknown) => {
      if (typeof value === 'object' && value !== null && 'seq' in value && value.seq === 2) {
        observed.push(taskChangedSince(history, 1))
      }
      return Reflect.apply(freeze, Object, [value])
    }) as typeof Object.freeze
    try {
      history.append(event)
    } finally {
      Object.freeze = freeze
    }
    expect(observed).toEqual([false])
    expect(taskChangedSince(history, 1)).toBe(true)
  })

  it('uses the returned array and its positions when entries is overridden', () => {
    const history = new History()
    const original = history.append(user('internal task'))
    const alerts = [history.append(notice())]
    let returned: readonly HistoryEntry[] = alerts
    let reads = 0
    Object.defineProperty(history, 'entries', { get() {
      reads++
      return () => returned
    } })
    expect(taskChangedSince(history, 0)).toBe(false)
    const customTask = { ...original, seq: 90 }
    returned = [alerts[0]!, customTask]
    expect(taskChangedSince(history, 1)).toBe(true)
    expect(taskChangedSince(history, 2)).toBe(false)
    expect(reads).toBe(3)
  })
})

describe('optional Rust task input index', () => {
  it('synchronizes new rows once, then queries the index without replaying them', () => {
    const prototype: object | undefined = getPersistentRustRuntime()?.HistoryIndex.prototype
    if (prototype === undefined) return
    const query = Object.getOwnPropertyDescriptor(prototype, 'taskChangedSince')
    const range = Object.getOwnPropertyDescriptor(prototype, 'recordUserInputRange')
    if (typeof query?.value !== 'function' || typeof range?.value !== 'function') return

    const queries: number[] = []
    const ranges: { start: number; length: number; cutoff: number }[] = []
    Object.defineProperty(prototype, 'taskChangedSince', { ...query, value(this: object, position: number) {
      queries.push(position)
      return Reflect.apply(query.value, this, [position])
    } })
    Object.defineProperty(prototype, 'recordUserInputRange', { ...range,
      value(this: object, start: number, sources: string, cutoff: number) {
        ranges.push({ start, length: sources.length, cutoff })
        return Reflect.apply(range.value, this, [start, sources, cutoff])
      },
    })
    try {
      const history = new History()
      const entries = history.appendBatch([{ event: user('indexed task') }, { event: notice() }])
      expect(ranges).toEqual([])
      expect(taskChangedSince(history, 1)).toBe(false)
      expect(taskChangedSince(history, 1)).toBe(false)
      expect(taskChangedSince(history, entries.length)).toBe(false)
      expect(taskChangedSince(history, 0)).toBe(true)
      expect(taskChangedSince(history, 0)).toBe(true)
      expect(ranges).toEqual([{ start: 1, length: 1, cutoff: 1 }, { start: 0, length: entries.length, cutoff: 0 }])
      expect(queries).toEqual([1, 0])
    } finally {
      Object.defineProperty(prototype, 'taskChangedSince', query)
      Object.defineProperty(prototype, 'recordUserInputRange', range)
    }
  })

  it.each([
    ['recordUserInputRange', 'taskChangedSince'], ['taskChangedSince', 'recordUserInputRange'],
  ] as const)('falls back when the carrier lacks %s', (missing, remaining) => {
    const prototype: object | undefined = getPersistentRustRuntime()?.HistoryIndex.prototype
    if (prototype === undefined) return
    const absent = Object.getOwnPropertyDescriptor(prototype, missing)
    const present = Object.getOwnPropertyDescriptor(prototype, remaining)
    if (typeof absent?.value !== 'function' || typeof present?.value !== 'function') return

    Object.defineProperty(prototype, missing, { ...absent, value: undefined })
    Object.defineProperty(prototype, remaining, { ...present, value() {
      throw new Error('a partial task index must not be used')
    } })
    try {
      const history = new History()
      const task = history.append(user('legacy task'))
      history.append(notice(), { op: 'replace', from: task.seq, to: task.seq })
      expect(taskChangedSince(history, 0)).toBe(true)
      expect(taskChangedSince(history, task.seq)).toBe(false)
    } finally {
      Object.defineProperty(prototype, missing, absent)
      Object.defineProperty(prototype, remaining, present)
    }
  })
})

describe('task input at the public run boundary', () => {
  it('leaves a late task incomplete when a subsequent notice replaces it in the projection', async () => {
    const history = new PublicHistory()
    history.append({ kind: 'user', message: publicTextMessage('initial task') })
    const registry = new ModelRegistry()
    class AnswerAdapter extends ModelAdapter {
      async *stream() {
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Initial answer.' } } as const
        yield { type: 'finish', reason: { kind: 'stop' } } as const
      }
    }
    registry.registerAdapter(['test'], new AnswerAdapter())
    let written = false
    let outcome
    for await (const event of runAgent({ registry, history, mode: 'basic', config: { provider: 'test', model: 'm' },
      maxTurns: 1, hooks: { onTurnEnd() {
        if (written) return
        written = true
        const lateTask = history.append({ kind: 'user', message: publicTextMessage('late task') })
        history.append({ kind: 'user', message: publicUserMessage(internalNotice) },
          { op: 'replace', from: lateTask.seq, to: lateTask.seq })
      } } })) {
      if (event.type === 'agent-end') outcome = event.outcome
    }
    const visibleContent = history.surface().flatMap(row => row.message.content)
    expect(visibleContent).not.toContainEqual({ type: 'text', text: 'late task' })
    expect(outcome).toMatchObject({ completed: false, text: 'Initial answer.' })
  })
})
