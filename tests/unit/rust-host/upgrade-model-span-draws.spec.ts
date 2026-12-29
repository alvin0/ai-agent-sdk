import { afterEach, expect, it, vi } from 'vitest'
import { createModelCallHandle } from '../../../packages/core/src/runtime/model-call-handle.ts'
import type { ModelInvocationContext } from '../../../packages/core/src/observation/report.ts'

afterEach(() => { vi.unstubAllGlobals() })

function source(log: string[], zero: Set<number>) {
  const draws = new Set<Uint8Array>()
  const receiver = {
    getRandomValues(data: Uint8Array) {
      log.push(`draw ${data.byteLength}`)
      if (this !== receiver || draws.has(data)) throw Error('reused entropy buffer or wrong receiver')
      draws.add(data)
      return data.fill(zero.has(draws.size) ? 0 : draws.size)
    },
  }
  vi.stubGlobal('crypto', receiver)
  return draws
}

function open(log: string[], started: (ctx: ModelInvocationContext) => void) {
  let sequence = 0
  return createModelCallHandle({
    context: {
      correlation: { runId: 'fixed' },
      scope: {
        nextSequence() { log.push('sequence'); return ++sequence },
        monotonicMs() { log.push('clock'); return 0 },
      },
    },
    options: { provider: 'fixture', model: 'test', messages: [] },
    resource: { sdkName: 'ai-agent-sdk', sdkVersion: 'test', runtime: 'unknown' },
    routePresent: true,
    dispatchState: () => 'unknown',
    async *stream(context) {
      started(context)
      yield { type: 'finish', reason: { kind: 'stop' } }
    },
  })
}

it('keeps entropy retries on the same side of the clock and advances invisible model events', async () => {
  const log: string[] = []
  source(log, new Set([1, 4, 6]))
  let correlation: ModelInvocationContext['correlation']
  const handle = open(log, context => { correlation = context.correlation })
  for await (const _chunk of handle) { /* drain */ }
  const report = await handle.report
  expect(log).toEqual([
    'draw 16', 'draw 16', 'clock', 'draw 16', 'draw 8', 'draw 8',
    'draw 16', 'draw 16', 'sequence', 'clock', 'clock', 'draw 16', 'sequence', 'clock',
  ])
  const identity = { runId: 'fixed', modelCallId: '02'.repeat(16), traceId: '03'.repeat(16), spanId: '05'.repeat(8) }
  expect(correlation).toEqual({ ...identity, parentSpanId: null })
  expect(report).toMatchObject(identity)
  expect(Object.isFrozen(correlation)).toBe(true)
  expect(Object.isFrozen(report.delivery)).toBe(true)
})

it('fails at the exhausted draw before sampling the next clock', () => {
  const log: string[] = []
  source(log, new Set([1, 2, 3, 4, 5, 6, 7, 8]))
  expect(() => open(log, () => {})).toThrow(/crypto.getRandomValues/)
  expect(log).toEqual(Array.from({ length: 8 }, () => 'draw 16'))
})
