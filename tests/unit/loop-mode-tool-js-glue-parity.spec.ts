import { expect, it } from 'vitest'
import { createTurnState } from '../../packages/core/src/agent/loop/turn/state.ts'
import { canStartWorkRound, prepareWorkRound } from '../../packages/core/src/agent/loop/turn/work-step.ts'
import { deliverTurn, runTurn, type RunTurnOptions } from '../../packages/core/src/agent/loop/run-turn.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/index.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { userInputTool } from '../../packages/core/src/agent/mode/run-agent-input.ts'
import { ProgramResultStore } from '../../packages/core/src/agent/tool/program-results.ts'
import { captureAgentCodeMode, captureSessionCodeMode, resolveCodeMode } from '../../packages/core/src/agent/tool/code-mode.ts'
import { authorizeToolCall, type PreparedToolCall } from '../../packages/core/src/agent/tool/pipeline-contract.ts'
import type { ToolDefinition } from '../../packages/core/src/agent/tool/definition.ts'
import { publicToolException, renderToolError, resolveToolErrorRendering, ToolError, toolErrorDisposition }
  from '../../packages/core/src/agent/tool/errors.ts'
import type { JsonValue } from '../../packages/core/src/primitives/index.ts'
import states from '../fixtures/parity/agent-loop/work-state.json'
import turnDelivery from '../fixtures/parity/agent-loop/turn-delivery.json'
import codeScopes from '../fixtures/parity/code-mode/core-scope.json'
import inputTool from '../fixtures/parity/deep-mode/user-input-tool.json'
import approvals from '../fixtures/parity/tool/authorization.json'
import rendering from '../fixtures/parity/tool/error-rendering.json'
import results from '../fixtures/parity/tool/program-results.json'

function jsonValue(value: unknown): unknown { return JSON.parse(JSON.stringify(value)) }

it.each(states)('replays work step admission for $input', async ({ input, output }) => {
  const controller = new AbortController()
  const options = {
    bounds: input.bounds, config: { model: 'fixture' }, toolChoice: 'none',
    history: {
      entries: () => input.sources.map(kind => ({ event: { kind: 'user', message: { source: { kind } } } })),
      surface: () => [], append: () => ({ seq: 1 }),
    },
  } as unknown as RunTurnOptions
  const state = createTurnState(options, controller.signal, async () => {})
  state.finalContext.steps = input.steps
  state.finalContext.retriedRounds = input.retried
  state.finalizeUntil = input.finalize
  state.timeSpent = () => input.time ?? 0
  if (input.abort) controller.abort()
  const position = state.position()
  const canStart = canStartWorkRound(state)
  const ready = await prepareWorkRound(state)
  expect({
    turn: state.turn, steps: state.steps, retriedRounds: state.retriedRounds, reminders: state.budgetReminders,
    position, canStart, ready, reason: state.reason ?? null,
  }).toEqual(output)
})

it('replays early iterator return and a failing delivery callback', async () => {
  const options = {
    history: new History(), registry: new ModelRegistry(), config: { provider: 'fixture', model: 'gpt-6-luna' },
  }
  const stream = runTurn(options)[Symbol.asyncIterator]()
  const first = await stream.next()
  const returned = await stream.return?.('closed')
  const stopped = await stream.next()
  expect(jsonValue({ first: first.value?.type, frozen: Object.isFrozen(first.value), returned, stopped }))
    .toEqual(turnDelivery.early)

  const seen: unknown[] = []
  const failure = { fixture: true }
  await expect(deliverTurn(options, event => {
    seen.push([event.type, Object.isFrozen(event)])
    throw failure
  })).rejects.toBe(failure)
  expect({ seen, same: true }).toEqual(turnDelivery.direct)
})

it.each(codeScopes)('replays code mode capture and narrowing for $input', ({ input, outcome, order }) => {
  const observed: unknown[] = []
  const runtime = {
    id: 'fixture', limits: { steps: 8, tokens: 20 },
    createTool(request: { readonly name: string }) {
      observed.push({ receiver: this.id, input: request })
      return { name: request.name + (input.wrong ? '-wrong' : '') } as ToolDefinition
    },
  }
  let actual: unknown
  try {
    actual = { value: resolveCodeMode(input.missing ? undefined : runtime, captureAgentCodeMode(input.agent),
      captureSessionCodeMode(input.session), { names: ['a', 'b'], defaults: ['a', 'b'], role: ['b'] }) ?? null }
  } catch (error) {
    const { name, message, code } = error as Error & { code?: string }
    actual = { name, message, code }
  }
  expect(jsonValue(actual)).toEqual(outcome)
  expect(observed).toEqual(order)
})

it.each(approvals)('replays tool authorization: $kind', async ({ kind, order, outcome }) => {
  const observed: unknown[] = []
  const thrown = { kind }
  const controller = new AbortController()
  const initial = { value: 1 }
  const replacement = kind.startsWith('replace')
  const interceptors = [{
    before(context: { args: { value: number } }, next: () => unknown) {
      observed.push(['before', context.args])
      return context.args.value === 2 ? next() : { kind: 'ask', reason: 'review' }
    },
    denied(_context: unknown, reason: string, by: string) {
      observed.push(['denied', reason, by])
      return Promise.resolve()
    },
    ...['allow', 'deny', 'abort'].includes(kind) ? { permission() {
      observed.push(['permission'])
      return { decision: kind }
    } } : {},
    ...replacement ? { permission() {
      observed.push(['permission'])
      return { decision: 'allow', updatedArgs: { value: kind === 'replace' ? 2 : 3 } }
    } } : {},
  }]
  const prepared = {
    context: { callId: 'fixture', toolName: 'tool', turn: 1, step: 1, args: initial, signal: controller.signal,
      tool: { parse(args: { value: number }) {
        observed.push(['parse', args])
        if (args.value === 3) throw thrown
        return args
      } } },
    options: { interceptors, position: {},
      ...kind === 'missing' ? {} : { approvals: { request(_request: unknown, signal: AbortSignal) {
        observed.push(['broker'])
        if (kind === 'broker-throws') throw thrown
        if (kind === 'publish-throws') return new Promise(resolve =>
          signal.addEventListener('abort', () => resolve('abort'), { once: true }))
        return Promise.resolve(kind === 'broker-deny' ? 'deny' : 'allow')
      } } },
      onApprovalRequest() {
        observed.push(['published'])
        if (kind === 'publish-throws') throw thrown
      },
      onApprovalSettled(status: string, error: unknown) { observed.push(['settled', status, error === thrown]) },
    },
  } as unknown as PreparedToolCall
  let actual: unknown
  try {
    const result = await authorizeToolCall(prepared)
    actual = result.kind === 'final' ? { result, args: initial } : { result: null, args: result.call.context.args }
  } catch (error) {
    const { name, message, code } = error as Error & { code?: string }
    actual = error === thrown ? { same: true } : { name, message, code }
  }
  expect(jsonValue(actual)).toEqual(outcome)
  expect(observed).toEqual(order)
})

it.each(inputTool.rows)('replays the user input tool: $kind', async ({ kind, events, state: expected, outcome }) => {
  const observed: unknown[] = []
  const failure = { fixture: kind }
  const state = { draftAnswer: 'draft', draftSeq: 2, completion: { summary: 'confirmed' } }
  const controller = new AbortController()
  const options = {
    mode: 'deep-human-in-loop', state, waitMs: kind === 'timeout' ? 1 : undefined,
    broker: { request() {
      observed.push(['broker'])
      if (kind === 'throws') throw failure
      if (kind === 'timeout') return new Promise(() => {})
      if (kind === 'aborted') return Promise.resolve('abort')
      return Promise.resolve({ answers: { scope: { answers: ['Small'] } } })
    } },
    accounting: {
      startOperation(name: string, detail: unknown) {
        observed.push(['start', name, detail])
        return 'operation'
      },
      endOperation(id: string, status: string, detail?: { error: unknown }) {
        observed.push(['end', id, status, detail?.error === failure])
      },
    },
    emit(event: { type: string; response?: unknown }) {
      observed.push([event.type, event.response ?? null])
      if (kind === 'publish-throws') throw failure
      return Promise.resolve()
    },
  } as unknown as Parameters<typeof userInputTool>[0]
  const questions = inputTool.questions.map(question => ({ ...question, allowFreeForm: true as const }))
  const context = { callId: 'input-call', turn: 1, step: 2, signal: controller.signal,
    concludeTurn() { observed.push(['concluded']) } } as unknown as Parameters<ReturnType<typeof userInputTool>['execute']>[1]
  let actual: unknown
  try { actual = { result: await userInputTool(options).execute({ questions }, context) } }
  catch (error) {
    const cause = error as Error | undefined
    actual = { identity: error === failure, name: cause?.name, message: cause?.message }
  }
  expect(jsonValue(actual)).toEqual(outcome)
  expect(jsonValue(state)).toEqual(expected)
  expect(observed).toEqual(events)
})

it.each(rendering.rows)('replays model-visible tool errors: $kind', ({ kind, input, output, unchanged }) => {
  const callbacks = {
    custom: ({ code, message }: { code: string; message: string }) => code + ' means ' + message,
    blank: () => '   ',
    throws: () => { throw 9 },
  }
  const value = input as Parameters<typeof renderToolError>[0]
  const override = kind === 'disabled' ? false : callbacks[kind as keyof typeof callbacks]
  const actual = renderToolError(value, override)
  expect(actual).toEqual(output)
  expect(actual === value).toBe(unchanged)
})

it.each(rendering.exceptions)('replays tool exception identity: $kind, public=$publicOnly', row => {
  const kind = row.kind as 'ordinary' | 'respond-to-model' | 'fatal'
  const error = kind === 'ordinary' ? new Error('private') : new ToolError('private', kind, 'CUSTOM')
  const returned = publicToolException(error, row.publicOnly) as ToolError
  expect(toolErrorDisposition(error)).toBe(row.disposition)
  expect(returned === error).toBe(row.same)
  expect(returned.message).toBe(row.message)
  expect(returned.code).toBe('code' in row ? row.code : undefined)
})

it('replays error-rendering validation', () => {
  expect(() => resolveToolErrorRendering(true)).toThrow(new TypeError(rendering.invalid.message))
})

it('replays turn-scoped result retention and expiry', () => {
  let at = 0
  let next = 0
  const definition = { name: 'child' } as ToolDefinition
  const store = new ProgramResultStore({ limits: results.limits, now: () => at, newHandle: () => 'h' + ++next })
  for (const { step, result, size, bytes } of results.rows) {
    const [kind, owner, value, stale] = step
    let actual: unknown = null
    switch (kind) {
      case 'save':
        actual = store.save({ owner: String(owner), value: value as JsonValue, definition, schema: 'validated',
          provenance: { toolName: 'child', callId: 'call', parentCallId: 'parent' } })
        break
      case 'load': actual = store.load(String(value), String(owner), () => stale ? undefined : definition); break
      case 'release': actual = store.release(String(value), String(owner)); break
      case 'time': at = Number(owner); break
      case 'close': store.close(); break
    }
    expect({ result: actual, size: store.size, bytes: store.bytes }).toEqual({ result, size, bytes })
  }
})
