import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { snapshotObservationSpan } from '../../packages/core/src/observation/port.ts'
import type { OperationStatus } from '../../packages/core/src/observation/event.ts'

it('replays an unsampled span snapshot and forwards the end callback to its original receiver', () => {
  const input = {
    correlation: {
      traceId: '11111111111111111111111111111111',
      spanId: '2222222222222222',
      parentSpanId: '3333333333333333',
      runId: 'recorded-run',
      modelCallId: 'recorded-model-call',
    },
    traceparent: '00-11111111111111111111111111111111-2222222222222222-00',
  }
  let call: readonly unknown[] | undefined
  const original = {
    ...input,
    end(status: OperationStatus, endedAt: string, monotonicMs: number) {
      call = [this === original, status, endedAt, monotonicMs]
    },
  }
  const snapshot = snapshotObservationSpan(original)
  expect(snapshot).toBeDefined()
  const { end, ...output } = snapshot!
  const endArgs = ['success', '2026-04-12T10:11:12.000Z', 7.5] as const
  end(...endArgs)
  const recording = { input, output, endArgs, call }
  const fixture = new URL('../fixtures/parity/observation/span-snapshot.json', import.meta.url)
  expect(recording).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
