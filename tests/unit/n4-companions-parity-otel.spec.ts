import recording from '../fixtures/parity/observation/n4-otel-lifecycle.json' with { type: 'json' }
import { trace, type Meter, type Tracer } from '@opentelemetry/api'
import { expect, it } from 'vitest'
import { createOpenTelemetryBridge } from '../../packages/observability-otel/src/bridge.ts'

it('replays OTel parent, terminal callback order, and diagnostics', async () => {
  const calls: unknown[] = []
  const diagnosticFailure = new Error('local observer failed')
  let next = 0
  const tracer = {
    startSpan(name: string, opts: { root: boolean; startTime: Date }, parent: Parameters<typeof trace.getSpanContext>[0]) {
      const index = ++next
      calls.push(['start', name, opts.root, opts.startTime, trace.getSpanContext(parent)?.spanId ?? null])
      return {
        spanContext: () => ({
          traceId: 'a'.repeat(32), spanId: String(index).padStart(16, '0'), traceFlags: index === 3 ? 256 : 0,
        }),
        setStatus(status: unknown) {
          calls.push(['status', index, status])
          if (index === 2) throw diagnosticFailure
        },
        end(time?: Date) { calls.push(['end', index, time ?? null]) },
      }
    },
  } as unknown as Tracer
  const meter = { createHistogram: () => ({}), createCounter: () => ({}) } as unknown as Meter
  const bridge = createOpenTelemetryBridge({
    tracer, meter, onDiagnostic(error) { calls.push(['diagnostic', error]); throw Error('contained') },
  })
  const input = {
    name: 'sdk.agent.run', runId: 'fixture', startedAt: '2030-01-02T03:04:00.000Z', monotonicMs: 0,
  } as const
  const root = bridge.openSpan(input)
  const child = bridge.openSpan({ ...input, name: 'sdk.model.call', parent: root.correlation })
  child.end('error', input.startedAt, 1)
  child.end('success', input.startedAt, 1)
  root.end('success', input.startedAt, 1)
  await Promise.resolve()
  expect(() => bridge.openSpan(input)).toThrow('supplied tracer returned an invalid or disconnected span context')
  const actual = JSON.parse(JSON.stringify({
    calls, diagnostics: bridge.diagnostics(),
    traceparents: [root.traceparent, child.traceparent], correlations: [root.correlation, child.correlation],
  }))
  expect(actual).toEqual(recording)
})
