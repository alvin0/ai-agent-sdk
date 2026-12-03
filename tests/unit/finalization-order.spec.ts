import { expect, it, vi } from 'vitest'
import { createTurnState } from '../../packages/core/src/agent/loop/turn/state.ts'
import { openFinalizeWindow } from '../../packages/core/src/agent/loop/turn/finalize-window.ts'
import { preserveFinalizedAnswer } from '../../packages/core/src/agent/loop/turn/finalized-answer.ts'
import { ensureTerminalAnswer } from '../../packages/core/src/agent/loop/turn/terminal-answer.ts'
import type { RunTurnOptions } from '../../packages/core/src/agent/loop/turn/types.ts'
import type { TurnEndReason } from '../../packages/core/src/agent/loop/types.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { createMessage, createUserMessage } from '../../packages/core/src/message/index.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'
import { createSpanId, createTraceId } from '../../packages/core/src/agent/trace/trace.ts'

const origin = { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: true } as const
const unrecovered = { kind: 'error', failure: { code: 'ADMISSION_DENIED', message: 'Admission denied' } } as const

function user(text: string) {
  return createUserMessage({ source: { kind: 'user' }, content: [{ type: 'text', text }] })
}

function assistant(text: string) {
  return createMessage({
    role: 'assistant', source: { kind: 'app', producer: 'fixture' }, content: [{ type: 'text', text }],
  })
}

function options(): RunTurnOptions {
  return { config: { provider: 'test', model: 'model' }, history: new History(), registry: new ModelRegistry() }
}

it('checks window admission before requesting a prompt and skips hooks on an active window', () => {
  const order: string[] = []
  const call = {
    ...options(),
    finalize: {
      tools: [],
      prompt: vi.fn(() => { order.push('prompt'); return user('confirm') }),
      confirmed: () => false,
    },
  }
  const row = {
    maxTotalTokens: 100, modelCallReports: [], options: call, reason: origin, text: 'draft',
    finalizeUntil: undefined, finalizeSteps: 1, workStep: 2, maxSteps: 3, signal: new AbortController().signal,
  }
  const admissionStop = (reason?: TurnEndReason) => () => { order.push('admit'); return reason }
  expect(openFinalizeWindow({ ...row, finalizeUntil: 3, admissionStop: admissionStop() })).toBeUndefined()
  expect(order).toEqual([])
  expect(openFinalizeWindow({ ...row, admissionStop: admissionStop(unrecovered) })).toBeUndefined()
  expect(order).toEqual(['admit'])
  expect(openFinalizeWindow({ ...row, admissionStop: admissionStop() })).toMatchObject({ origin, until: 3 })
  expect(order).toEqual(['admit', 'admit', 'prompt'])
})

it('calls confirmation with its original receiver only for completed visible text', async () => {
  const call = options()
  const confirmed = vi.fn(function (this: RunTurnOptions['finalize']) { return this === finalize })
  const finalize = { tools: [], prompt: () => undefined, confirmed }
  const root = { traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null }
  const aborted = { kind: 'aborted' } as const
  const completed = { kind: 'completed' } as const
  const shared = {
    finalizePromptSeq: undefined, options: { ...call, finalize }, emit: async () => {}, root,
    forcedText: 'draft', forcedMessage: undefined, finalizeOrigin: origin,
  }
  expect(await preserveFinalizedAnswer({ ...shared, reason: aborted, text: 'partial answer' }))
    .toEqual({ reason: aborted, text: 'draft' })
  expect(await preserveFinalizedAnswer({ ...shared, reason: completed, text: '  ' }))
    .toEqual({ reason: origin, text: 'draft' })
  expect(confirmed).not.toHaveBeenCalled()
  expect(await preserveFinalizedAnswer({ ...shared, reason: completed, text: 'confirmed answer' }))
    .toEqual({ reason: origin, text: 'confirmed answer' })
  expect(confirmed).toHaveBeenCalledTimes(1)
})

it('preserves a real admission reason when accepted input follows the last valid answer', async () => {
  const order: string[] = []
  const call = options()
  const state = createTurnState({
    ...call,
    hooks: {
      onTerminalRecovery: context => {
        order.push('formatter')
        expect(context.reason).toBe(unrecovered)
        return 'The follow-up could not be answered.'
      },
    },
  }, new AbortController().signal, async event => { order.push(event.type) })
  state.reason = { kind: 'completed' }
  state.text = 'answered'
  state.admissionStop = () => { order.push('admission'); return unrecovered }
  call.history.append({ kind: 'user', message: user('request') })
  call.history.append({ kind: 'assistant', message: assistant('answered') })
  await ensureTerminalAnswer(state)
  expect(order).toEqual([])
  call.history.append({ kind: 'user', message: user('follow-up') })
  await ensureTerminalAnswer(state)
  expect(order.slice(0, 4)).toEqual(['admission', 'admission', 'formatter', 'assistant-message'])
  expect(state.reason).toBe(unrecovered)
  expect(state.text).toBe('The follow-up could not be answered.')
})
