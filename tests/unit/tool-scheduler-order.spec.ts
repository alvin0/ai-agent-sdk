import { expect, it } from 'vitest'
import { ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { defineTool, History, runToolCalls, ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'
import { createSpanId, createTraceId } from '../../packages/core/src/agent/trace/trace.ts'

it('prepares calls lazily and publishes each parallel segment in model order', async () => {
  const order: string[] = []
  let releaseFirst!: () => void
  const firstMayFinish = new Promise<void>(resolve => { releaseFirst = resolve })
  const catalog = new ToolRegistry()
  catalog.register(defineTool({
    name: 'ordered', description: 'Record the scheduler effect order.', parameters: { type: 'object' },
    parse: value => value as { number: number },
    isConcurrencySafe: ({ number }) => {
      order.push(`prepare:${number}`)
      return number !== 4
    },
    execute: async ({ number }) => {
      order.push(`start:${number}`)
      if (number === 1) await firstMayFinish
      if (number === 2) releaseFirst()
      return { number }
    },
  }))
  const parentTrace = {
    traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null,
  } as unknown as Parameters<typeof runToolCalls>[0]['parentTrace']
  const outcome = await runToolCalls({
    catalog, parentTrace, history: new History(), position: { turn: 1, step: 1 },
    signal: new AbortController().signal, maxParallel: 2, maxDurationMs: 1_000,
    calls: [1, 2, 3, 4, 5].map(number => ({
      callId: ToolCallId(String(number)), toolName: 'ordered', rawArguments: JSON.stringify({ number }),
    })),
    emit: async event => {
      if (event.type === 'tool-result') order.push(`result:${event.call.callId}`)
    },
  })

  expect(order).toEqual([
    'prepare:1', 'start:1', 'prepare:2', 'start:2', 'result:1', 'result:2',
    'prepare:3', 'start:3', 'prepare:4', 'result:3', 'start:4', 'result:4',
    'prepare:5', 'start:5', 'result:5',
  ])
  expect(outcome.results.map(result => result.isError)).toEqual([false, false, false, false, false])
  expect(outcome.budgeted).toBe(5)
})
