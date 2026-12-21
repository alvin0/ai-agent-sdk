import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { History } from '../../packages/core/src/agent/history/history.ts'
import { createSpanId, createTraceId } from '../../packages/core/src/agent/trace/trace.ts'
import { streamModelRound } from '../../packages/core/src/agent/loop/turn/model-round-stream.ts'
import { ModelAdapter, ModelRegistry, type StreamChunk } from '../../packages/core/src/index.ts'

const fixture = new URL('../fixtures/parity/turn-stream/pump-glue.json', import.meta.url)

it('replays model pulls, synthetic phases, event backpressure, and suppressed late deltas', async () => {
  const order: string[] = []
  const pieces: StreamChunk[] = [
    { type: 'text-delta', index: 0, text: 'visible' },
    { type: 'block-end', index: 0, block: { type: 'text', text: 'visible' } },
    { type: 'text-delta', index: 0, text: 'late' },
    { type: 'finish', reason: { kind: 'stop' } },
  ]
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    override async *stream(): AsyncIterable<StreamChunk> {
      try {
        for (const [index, piece] of pieces.entries()) {
          order.push('pull:' + index)
          yield piece
        }
      } finally { order.push('close') }
    }
  })
  const signal = new AbortController().signal
  const trace = { traceId: createTraceId(), spanId: createSpanId(), parentSpanId: null }
  const config = { provider: 'fixture', model: 'gpt-6-luna' }
  let notifyRead!: () => void
  let releaseRead!: () => void
  const first = new Promise<void>(resolve => { notifyRead = resolve })
  const release = new Promise<void>(resolve => { releaseRead = resolve })
  const pending = streamModelRound({
    options: { config, registry, history: new History() }, signal, root: trace, trace,
    turn: 1, step: 1, phase: 'process', position: { workStep: 1, finalizing: false },
    forcedFinal: false, finalOutput: false, initialMessages: [], afterToolCallIds: [], generation: 0, entries: 0,
    emitMaintenance: async () => {},
    async emit(event) {
      if (event.type !== 'text-delta') return
      order.push('emit:' + event.phase + ':' + event.text)
      notifyRead()
      await release
      order.push('ack')
    },
  }, { ...config, messages: [] })
  await first
  order.push('consumer-ready')
  releaseRead()
  const result = await pending
  const actual = { order, usageRequired: result.usageRequired, usageUnavailable: result.usageUnavailable }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
