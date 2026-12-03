import { expect, it } from 'vitest'
import { UNCHANGED_ANSWER_MARKER } from '../../packages/core/src/agent/loop/control-text.ts'
import type { TurnEndContext, TurnOutcome } from '../../packages/core/src/agent/loop/events.ts'
import { AGENT_CONTROL_TOOLS } from '../../packages/core/src/agent/mode/control-tools.ts'
import {
  createAnswerEventHandler, shouldMarkCutAnswer, type AnswerEventState,
} from '../../packages/core/src/agent/mode/run-agent-answer.ts'
import { deepHooks, UNVERIFIED_ANSWER_LIMIT } from '../../packages/core/src/agent/mode/run-agent-hooks.ts'
import {
  processAgentToolResult, processAgentTurnProgress, type AgentTurnProgress,
} from '../../packages/core/src/agent/mode/run-agent-progress.ts'
import type { AgentRunEvent, DeepState, RunAgentOptions } from '../../packages/core/src/agent/mode/run-agent.ts'
import { isAgentCompletionEligible } from '../../packages/core/src/agent/mode/support/completion.ts'

function state(): DeepState {
  return {
    completion: undefined, completionInvalidated: undefined, userAborted: false, unverifiedAnswers: 0,
    draftAnswer: undefined, draftSeq: undefined, markerReply: false, markerCut: false, orphanMarkerNudged: false,
  }
}

function context(text: string): TurnEndContext {
  return { outcome: { text, reason: { kind: 'completed' } }, canContinue: true } as TurnEndContext
}

function history(outputs: unknown[]): RunAgentOptions['history'] {
  return {
    entries: () => [],
    append: (write: unknown) => { outputs.push(write) },
  } as unknown as RunAgentOptions['history']
}

it('honors user hook yields without reading the self-check state', async () => {
  const current = state()
  Object.defineProperty(current, 'completion', { get() { throw new Error('unexpected completion check') } })
  const output: unknown[] = []
  const yieldDecision = { kind: 'yield' } as const
  const hooks = deepHooks({ onTurnEnd: () => yieldDecision }, history(output), current)
  await expect(hooks.onTurnEnd!(context('answer'))).resolves.toBe(yieldDecision)
  expect(output).toEqual([])
})

it('records draft text below the self-check limit and nudges an orphan marker only once', async () => {
  const current = state()
  const output: unknown[] = []
  const hooks = deepHooks(undefined, history(output), current)
  current.unverifiedAnswers = UNVERIFIED_ANSWER_LIMIT - 2
  await hooks.onTurnEnd!(context('a draft'))
  await hooks.onTurnEnd!(context('the limit is now reached'))
  expect(current.unverifiedAnswers).toBe(UNVERIFIED_ANSWER_LIMIT)
  expect(current.draftAnswer).toBe('a draft')
  expect(output).toHaveLength(1)

  current.draftAnswer = undefined
  current.completion = { summary: 'checked', evidence: [] }
  current.markerReply = true
  await hooks.onTurnEnd!(context(UNCHANGED_ANSWER_MARKER))
  await hooks.onTurnEnd!(context(UNCHANGED_ANSWER_MARKER))
  expect(current.orphanMarkerNudged).toBe(true)
  expect(output).toHaveLength(2)
})

it('short-circuits terminal getters and rethrows the original accessor error', () => {
  let coercions = 0
  const failure = { toString() { coercions++; return 'caller error' } }
  let reasons = 0
  const terminal = {
    get reason() { reasons++; return { kind: 'completed' } },
    get text() { throw failure },
  } as unknown as TurnOutcome
  try {
    isAgentCompletionEligible('basic', terminal, state())
    throw new Error('the terminal accessor did not throw')
  } catch (error) {
    expect(error).toBe(failure)
  }
  expect(coercions).toBe(0)
  expect(reasons).toBe(2)

  Object.defineProperty(terminal, 'yielded', { value: true })
  expect(isAgentCompletionEligible('basic', terminal, state())).toBe(false)
  expect(reasons).toBe(2)
})

it.each([undefined, 7, 'provider error', Symbol('provider error')])('preserves the thrown value %s', failure => {
  const terminal = {
    get reason() { throw failure },
  } as unknown as TurnOutcome
  try {
    isAgentCompletionEligible('basic', terminal, state())
    throw new Error('the terminal accessor did not throw')
  } catch (error) {
    expect(error).toBe(failure)
  }
})

function toolResult(toolName: string, value: unknown, dispatched = true) {
  return {
    type: 'tool-result', dispatched, call: { toolName }, result: { isError: false, value },
  } as Extract<AgentRunEvent, { type: 'tool-result' }>
}

it('admits one accepted submission and invalidates it only after dispatched substantive work', () => {
  const writes: unknown[] = []
  const current = state()
  const progress: AgentTurnProgress = {
    options: { history: history(writes) } as RunAgentOptions, state: current,
    tools: undefined, stepCalls: [], completionCandidate: undefined,
  }
  const submission = toolResult(AGENT_CONTROL_TOOLS.complete, { accepted: true, summary: 'checked', evidence: [] })
  const end = { type: 'step-end' } as AgentRunEvent
  processAgentToolResult(submission, progress)
  processAgentToolResult(submission, progress)
  processAgentTurnProgress(end, progress)
  expect(current.completion).toBeUndefined()

  processAgentTurnProgress({ type: 'step-start' } as AgentRunEvent, progress)
  processAgentToolResult(submission, progress)
  processAgentTurnProgress(end, progress)
  expect(current.completion).toEqual({ summary: 'checked', evidence: [] })
  processAgentToolResult(toolResult('another_tool', {}, false), progress)
  expect(current.completion).toBeDefined()
  processAgentToolResult(toolResult('another_tool', {}), progress)
  expect(current.completion).toBeUndefined()
  expect(current.completionInvalidated).toBe('tool')
})

function answerHarness() {
  const emitted: AgentRunEvent[] = []
  const ctx: AnswerEventState = {
    options: { history: history([]) } as RunAgentOptions, deep: true, deepState: state(),
    emit: async event => { emitted.push(event) }, heldEvents: [],
    kept: undefined, sanitized: undefined, orphan: undefined, keptRestored: false, lastRequestSeq: 0,
    draftMessageId: undefined, keptTextEmitted: false, markerCandidate: true, candidateText: '',
    candidateBlocks: new Map(),
    flushHeld: async () => { emitted.push(...ctx.heldEvents.splice(0)) },
    dropHeldText: async () => {
      const other = ctx.heldEvents.splice(0).filter(event => event.type !== 'text-delta' && event.type !== 'text-end')
      emitted.push(...other)
    },
  }
  return { ctx, emitted, forward: createAnswerEventHandler(ctx) }
}

it('flushes original UTF-16 event objects when a possible marker diverges', async () => {
  const { ctx, emitted, forward } = answerHarness()
  const first = {
    type: 'text-delta', index: 3, text: '\u00a0' + UNCHANGED_ANSWER_MARKER.slice(0, 7),
  } as AgentRunEvent
  const reasoning = { type: 'reasoning-delta', text: 'retained' } as AgentRunEvent
  const last = { type: 'text-delta', index: 3, text: '\ud800 prose 😀' } as AgentRunEvent
  await forward(first)
  await forward(reasoning)
  expect(emitted).toHaveLength(0)
  await forward(last)
  expect(emitted).toHaveLength(3)
  expect(emitted[0]).toBe(first)
  expect(emitted[1]).toBe(reasoning)
  expect(emitted[2]).toBe(last)
  expect(ctx.markerCandidate).toBe(false)
})

it('drops a cut marker but preserves the original reasoning and terminal event', async () => {
  const { ctx, emitted, forward } = answerHarness()
  const part = { type: 'text-delta', index: 0, text: UNCHANGED_ANSWER_MARKER.slice(0, 9) } as AgentRunEvent
  const reasoning = { type: 'reasoning-delta', text: 'retained' } as AgentRunEvent
  const terminal = { type: 'turn-end' } as AgentRunEvent
  await forward(part)
  await forward(reasoning)
  expect(shouldMarkCutAnswer(ctx)).toBe(true)
  await forward(terminal)
  expect(ctx.deepState.markerCut).toBe(true)
  expect(emitted).toHaveLength(2)
  expect(emitted[0]).toBe(reasoning)
  expect(emitted[1]).toBe(terminal)
})
