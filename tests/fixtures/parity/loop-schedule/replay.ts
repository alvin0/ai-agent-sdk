import { History, ToolRegistry, defineTool, runToolCalls } from '../../../../packages/core/src/agent-public.ts'
import { ToolCallId } from '../../../../packages/core/src/index.ts'
import { createSpanId, createTraceId } from '../../../../packages/core/src/agent/trace/trace.ts'

export const seeds = [17, 42, 129]

export async function replaySchedule(seed: number) {
  const catalog = new ToolRegistry()
  const log: string[] = []
  let state = seed
  const modes = Array.from({ length: 9 }, () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    return (state >>> 29) > 2
  })
  catalog.register(defineTool({
    name: 'record', description: 'Record a scheduled call.', parameters: { type: 'object' },
    parse: value => value as { index: number },
    isConcurrencySafe: ({ index }) => {
      log.push(`prepare:${index}`)
      return modes[index] === true
    },
    execute: ({ index }) => { log.push(`start:${index}`); return { index } },
  }))
  const result = await runToolCalls({
    catalog, history: new History(), position: { turn: 1, step: 1 },
    parentTrace: { traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null },
    signal: new AbortController().signal, maxParallel: 2 + seed % 2, dispatchLimit: 4 + seed % 3,
    calls: modes.map((_, index) => ({
      callId: ToolCallId(String(index)), toolName: 'record', rawArguments: JSON.stringify({ index }),
    })),
    emit: async event => {
      if (event.type === 'tool-result') log.push(`result:${event.call.callId}:${event.declined === true}`)
    },
  })
  return { seed, modes, log, dispatched: result.dispatched, declined: result.declined, budgeted: result.budgeted }
}
