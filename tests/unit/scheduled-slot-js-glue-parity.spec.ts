import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { ProgramResultStore } from '../../packages/core/src/agent/tool/program-results.ts'
import { defineTool } from '../../packages/core/src/agent/tool/definition.ts'
import { nestedToolPort } from '../../packages/core/src/agent/tool/nested.ts'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'
import { scheduleToolCalls } from '../../packages/core/src/agent/loop/schedule-host.ts'
import type { AgentEvent } from '../../packages/core/src/agent/loop/event-types.ts'
import { createSpanId, createTraceId } from '../../packages/core/src/agent/trace/trace.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'

const fixture = new URL('../fixtures/parity/loop-schedule/slot-program-glue.json', import.meta.url)

it('replays recovered and declined slots and an exclusive program with retained child output', async () => {
  const catalog = new ToolRegistry()
  const history = new History()
  const order: string[] = []
  const children: unknown[] = []
  const programResults = new ProgramResultStore()
  const emit = async (event: AgentEvent) => {
    if (event.type === 'tool-call') order.push('call:' + event.call.callId)
    if (event.type === 'tool-result') {
      order.push('result:' + event.call.callId + ':' + (event.recovered ? 'recovered' : event.declined ? 'declined' : 'ran'))
    }
  }
  catalog.register(defineTool({
    name: 'read', description: 'Read a fixture value.', parameters: {},
    execute(_args, context) {
      order.push('body:' + context.callId)
      return { answer: 7 }
    },
  }))
  catalog.register(defineTool({
    name: 'program', description: 'Call a fixture child.', parameters: {},
    async execute(_args, context) {
      const port = nestedToolPort(context)!
      const result = await port.call('read', {}, { retain: true })
      if (!result.ok || !result.handle) throw new Error('Expected retained result')
      children.push({ ok: result.ok, schema: result.schema, value: result.value, retained: true })
      const loaded = port.load(result.handle)
      if (!loaded.ok) throw new Error('Expected retained value to remain available')
      children.push({ ok: loaded.ok, schema: loaded.schema, value: loaded.value,
        callId: loaded.provenance.callId, parentCallId: loaded.provenance.parentCallId })
      children.push(port.release(result.handle), await port.call('read', {}))
      context.addContext('program finished')
      context.concludeTurn()
      return 'done'
    },
  }))
  const outcome = await scheduleToolCalls({
    calls: [
      { callId: ToolCallId('cached'), toolName: 'read', rawArguments: '{}' },
      { callId: ToolCallId('restricted'), toolName: 'read', rawArguments: '{}' },
      { callId: ToolCallId('outer'), toolName: 'program', rawArguments: '{}' },
    ],
    signal: new AbortController().signal, catalog, history, position: { turn: 1, step: 1 },
    parentTrace: { traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null },
    emit,
    recover: call => call.callId === 'cached'
      ? { isError: false, value: 'cached', content: [{ type: 'text', text: 'cached' }] } : undefined,
    async checkpoint(context) {
      if (context.kind === 'before-tool-dispatch') order.push('checkpoint:' + context.call.callId)
    },
  }, {
    restrict: call => call.callId === 'restricted' ? 'steps' : undefined,
    programs: new Map([['program', { allow: ['read'], maxCalls: 1 }]]), programResults,
  })
  const actual = { order, outcome, children, history: history.entries().map(entry => entry.event.kind) }
  expect(JSON.parse(JSON.stringify(actual))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
