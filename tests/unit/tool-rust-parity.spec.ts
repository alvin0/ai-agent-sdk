import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { defineTool, executionModeOf, renderJsonValue, type ToolDefinition } from '../../packages/core/src/agent/tool/definition.ts'
import { jsonErrorOffset } from '../../packages/core/src/agent/tool/json-error-offset.ts'
import { truncateMiddleToTokens } from '../../packages/core/src/agent/tool/output-budget/token-budget.ts'
import { checkOutputSchema } from '../../packages/core/src/agent/tool/output-schema-tree.ts'
import { classifyApproval } from '../../packages/core/src/agent/tool/permission.ts'
import { ToolCallId } from '../../packages/core/src/primitives/brand.ts'
import { dispatchToolCall } from '../../packages/core/src/agent/tool/pipeline.ts'
import { parseRawArguments, toolFailure } from '../../packages/core/src/agent/tool/pipeline-support.ts'
import { requireToolRuntime, toolCallback } from '../../packages/core/src/agent/tool/rust-tool.ts'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { runToolCalls, type RunToolCallsOptions } from '../../packages/core/src/agent/loop/schedule.ts'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { createSpanId, createTraceId } from '../../packages/core/src/agent/trace/trace.ts'
import type { JsonValue } from '../../packages/core/src/primitives/index.ts'

type Row<I, R> = { input: I; result: R }
const fixture = JSON.parse(readFileSync(new URL('../fixtures/parity/tool/typescript.json', import.meta.url), 'utf8'),
  (_, value) => value && typeof value === 'object' && Array.isArray(value.utf16)
    ? String.fromCharCode(...value.utf16) : value) as {
  arguments: (Row<string, ReturnType<typeof parseRawArguments>> & { negativeZero?: boolean; infinite?: boolean })[]
  offsets: { input: string; offset: number }[]
  windows: (Row<string, ReturnType<typeof truncateMiddleToTokens>> & { budget: number })[]
  schemas: { schema: JsonValue; input: JsonValue; verdict: string }[]
  approvals: { input: string; verdict: number }[]
  schedule: { input: [number, number, number, number]; action: number }[]
  render: Row<JsonValue | undefined, ReturnType<typeof renderJsonValue>>[]
  failures: { message: string; code: string; result: ReturnType<typeof toolFailure> }[]
  modes: { input?: boolean; mode: string }[]
}

describe('TypeScript tool recordings', () => {
  it.each(fixture.arguments)('decodes $input', ({ input, result, negativeZero, infinite }) => {
    const value = negativeZero ? -0 : infinite ? Infinity : undefined
    expect(parseRawArguments(input)).toEqual(negativeZero || infinite ? { ok: true, value } : result)
  })

  it.each(fixture.offsets)('locates the invalid token in $input', ({ input, offset }) => {
    expect(jsonErrorOffset(input)).toBe(offset)
  })

  it.each(fixture.windows)('shapes the output window at $budget tokens', ({ input, budget, result }) => {
    expect(truncateMiddleToTokens(input, budget)).toEqual(result)
  })

  it.each(fixture.schemas)('validates $schema', ({ schema, input, verdict }) => {
    expect(checkOutputSchema(schema, input)).toBe(verdict)
  })

  it.each(fixture.approvals)('classifies approval $input', ({ input, verdict }) => {
    expect(classifyApproval(input)).toBe(verdict)
  })

  it.each(fixture.schedule)('chooses the scheduler action for $input', ({ input, action }) => {
    expect(requireToolRuntime().toolScheduleAction(...input)).toBe(action)
  })

  it.each(fixture.render)('renders $input', ({ input, result }) => {
    expect(renderJsonValue(input)).toEqual(result)
  })

  it.each(fixture.failures)('shapes tool failure $code', ({ message, code, result }) => {
    expect(toolFailure(message, code)).toEqual(result)
  })

  it.each(fixture.modes)('classifies concurrency for $input', ({ input, mode }) => {
    const tool: ToolDefinition | undefined = input === undefined ? undefined : {
      name: 'test', description: 'Classify concurrency.', parameters: {}, execute: () => null,
      isConcurrencySafe: () => input,
    }
    expect(executionModeOf(tool, {})).toBe(mode)
  })

  it.each([undefined, null, 'rejected', Object.freeze({ reason: 'user rejection' })])(
    'preserves the thrown value through a callback effect (%j)', async thrown => {
      await expect(toolCallback('execute', () => { throw thrown })).rejects.toBe(thrown)
    },
  )
})

it('replays the TypeScript add-tool run with ordered parallel results', async () => {
  const recording = JSON.parse(readFileSync(new URL('../fixtures/parity/tool/parallel.json', import.meta.url),
    'utf8')) as { calls: RunToolCallsOptions['calls']; order: string[]; outcome: unknown }
  const order: string[] = []
  let releaseFirst!: () => void
  const first = new Promise<void>(resolve => { releaseFirst = resolve })
  const catalog = new ToolRegistry()
  catalog.register(defineTool({
    name: 'add', description: 'Add one to the input.', parameters: { type: 'object' },
    parse: value => value as { value: number },
    isConcurrencySafe({ value }) {
      order.push('prepare:' + value)
      return value !== 4
    },
    async execute({ value }) {
      order.push('start:' + value)
      if (value === 1) await first
      if (value === 2) releaseFirst()
      return value + 1
    },
  }))
  const outcome = await runToolCalls({
    calls: recording.calls, catalog, history: new History(), maxParallel: 2,
    signal: new AbortController().signal, position: { turn: 1, step: 1 },
    parentTrace: { traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null },
    async emit(event) { if (event.type === 'tool-result') order.push('result:' + event.call.callId) },
  })
  expect(order).toEqual(recording.order)
  expect(outcome).toEqual(recording.outcome)
})

it('keeps thrown accessors untouched while Rust relays a tool effect failure', async () => {
  let inspected = false
  const failure = Object.defineProperty({}, 'message', {
    get() { inspected = true; return 'lazy error message' },
  })
  await expect(toolCallback('approve', () => { throw failure })).rejects.toBe(failure)
  expect(inspected).toBe(false)
})

it('relays a synchronous broker failure before publishing the approval request', async () => {
  const original = new Error('broker unavailable')
  let published = false
  const catalog = new ToolRegistry()
  catalog.register(defineTool({ name: 'add', description: 'Add one.', parameters: {}, execute: () => 1 }))
  const pending = dispatchToolCall({
    catalog, signal: new AbortController().signal, position: { turn: 1, step: 1 },
    call: { callId: ToolCallId('approval-failure'), toolName: 'add', rawArguments: '{}' },
    interceptors: [{ name: 'ask', before: async () => ({ kind: 'ask' }) }],
    approvals: { request() { throw original } },
    onApprovalRequest() { published = true },
  })
  await expect(pending).rejects.toBe(original)
  expect(published).toBe(false)
})
