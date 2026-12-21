import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { createCoreSpan } from '../../packages/core/src/observation/port.ts'
import type { ObservationResource } from '../../packages/core/src/observation/event.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'
import { createModelCallHandle } from '../../packages/core/src/runtime/model-call-handle.ts'

const cases = ['complete', 'return', 'throw', 'open-error', 'read-error'] as const

async function record(scenario: typeof cases[number]) {
  const effects: string[] = []
  const chunks: StreamChunk[] = []
  const observation: string[] = []
  const failure = Object.freeze({
    message: 'fixture failure',
    then(resolve: (value: unknown) => void) {
      effects.push('unexpected thenable assimilation')
      resolve(undefined)
    },
  })
  const output = { type: 'text-delta', index: 0, text: 'hello' } as const
  const usage = { type: 'usage', usage: { inputTokens: 4, outputTokens: 2 } } as const
  const finish = { type: 'finish', reason: { kind: 'stop' } } as const
  const source = [output, usage, finish]
  let sent = false
  let cursor = 0
  let clock = 100
  const time = vi.spyOn(performance, 'now').mockImplementation(() => clock)
  try {
    const handle = createModelCallHandle({
      options: { provider: 'fixture', model: 'fixture', messages: [] },
      resource: {} as ObservationResource,
      routePresent: true,
      context: {
        observation: {
          mode: 'audit',
          openSpan(input) {
            observation.push('open:' + input.name)
            const core = createCoreSpan(input)
            return { ...core, end(status) { observation.push('span:' + status) } }
          },
          capture(event) {
            observation.push('capture:' + event.phase)
            return { eventId: event.eventId, status: 'accepted', durable: true, boundary: 'local-durable' }
          },
          async checkpoint(event) {
            observation.push('checkpoint:' + event.phase)
            return { eventId: event.eventId, status: 'accepted', durable: true, boundary: 'local-durable' }
          },
        },
      },
      dispatchState: () => sent ? 'unknown' : 'not-sent',
      stream() {
        effects.push('begin')
        if (scenario === 'open-error') throw failure
        sent = true
        return {
          [Symbol.asyncIterator]() {
            return {
              async next(): Promise<IteratorResult<StreamChunk>> {
                effects.push('read')
                clock += 7
                if (scenario === 'read-error' && cursor > 0) throw failure
                const chunk = source[cursor++]
                return chunk ? { value: chunk, done: false } : { value: undefined, done: true }
              },
              async return() {
                effects.push('close')
                return { value: undefined, done: true }
              },
            }
          },
        }
      },
    })
    const iterator = handle[Symbol.asyncIterator]()
    let errorIdentity: boolean | undefined
    try {
      if (scenario === 'throw') await iterator.throw!(failure)
      for (;;) {
        const next = await iterator.next()
        if (next.done) break
        chunks.push(next.value)
        if (scenario === 'return') {
          await iterator.return!()
          break
        }
      }
    } catch (error) {
      errorIdentity = error === failure
    }
    const report = await handle.report
    for (const [index, chunk] of chunks.entries()) expect(chunk).toBe(source[index])
    return { scenario, effects, chunks: chunks.map(chunk => chunk.type), observation, errorIdentity,
      report: { status: report.status, dispatchState: report.dispatchState, coverage: report.coverage,
        reported: report.reported, delivery: report.delivery, durationMs: report.durationMs, firstOutputMs: report.firstOutputMs } }
  } finally {
    time.mockRestore()
  }
}

it('replays the TypeScript model call iterator and its terminal accounting', async () => {
  const rows = []
  for (const scenario of cases) rows.push(await record(scenario))
  const fixture = new URL('../fixtures/parity/runtime/model-call-js-glue.json', import.meta.url)
  expect(JSON.parse(JSON.stringify(rows))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
