import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { AgentSdkError } from '../../packages/core/src/errors/agent-sdk-error.ts'
import type { ObservationResource } from '../../packages/core/src/observation/event.ts'
import { createCoreSpan, type CaptureReceipt } from '../../packages/core/src/observation/port.ts'
import { createModelCallHandle } from '../../packages/core/src/runtime/model-call-handle.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'

const scenarios = ['accepted', 'refused', 'throw'] as const

async function record(scenario: typeof scenarios[number]) {
  let clock = 100
  const time = vi.spyOn(performance, 'now').mockImplementation(() => clock)
  const events: string[] = []
  const failure = new Error('fixture exporter failure')
  const caller = new AbortController().signal
  let checkpointSignalIdentity: boolean | undefined
  let checkpointError: unknown
  let idempotent: boolean | undefined
  let sent = false
  try {
    const handle = createModelCallHandle({
      options: { provider: 'fixture', model: 'model', messages: [] },
      resource: {} as ObservationResource,
      routePresent: true,
      dispatchState: () => sent ? 'unknown' : 'not-sent',
      context: {
        observation: {
          mode: 'audit',
          openSpan(input) {
            events.push('open:' + input.name)
            return { ...createCoreSpan(input), end(status) { events.push('end:' + status) } }
          },
          capture(event) {
            events.push('capture:' + event.name + ':' + event.phase)
            return { eventId: event.eventId, status: 'accepted', durable: true, boundary: 'local-durable' }
          },
          async checkpoint(event, signal): Promise<CaptureReceipt> {
            events.push('checkpoint:' + event.name + ':' + event.phase)
            if (event.name === 'sdk.provider.attempt') {
              checkpointSignalIdentity = signal === caller
              if (scenario === 'throw') throw failure
              if (scenario === 'refused') {
                return { eventId: event.eventId, status: 'rejected', durable: false, boundary: 'none',
                  reason: 'exporter-unavailable' }
              }
            }
            return { eventId: event.eventId, status: 'accepted', durable: true, boundary: 'local-durable' }
          },
        },
      },
      async *stream(context): AsyncGenerator<StreamChunk> {
        context.declareProviderAttemptAccounting!()
        context.recordProviderRetry!({ nextAttemptNumber: 1, delayMs: 5, failureCode: 'RATE_LIMIT' })
        try {
          const attempt = await context.startProviderAttempt!({
            provider: 'fixture', model: 'model', method: 'POST', origin: 'https://example.test',
          }, caller)
          sent = true
          clock += 7
          yield { type: 'text-delta', index: 0, text: 'hello' }
          clock += 5
          const report = attempt.end({ status: 'success', dispatchState: 'sent', reported: { inputTokens: 4 },
            httpStatus: 200, providerRequestId: 'example' })
          idempotent = report === attempt.end({ status: 'error', dispatchState: 'unknown' })
          // A provider can emit a partial usage row after the attempt closes.
          const usage = { outputTokens: 2 } as Extract<StreamChunk, { type: 'usage' }>['usage']
          yield { type: 'usage', usage }
        } catch (error) {
          checkpointError = error
        }
        yield { type: 'finish', reason: { kind: 'stop' } }
      },
    })
    for await (const chunk of handle) events.push('chunk:' + chunk.type)
    const report = await handle.report
    const error = checkpointError instanceof AgentSdkError
      ? { name: checkpointError.name, code: checkpointError.code, causeIdentity: checkpointError.cause === failure }
      : undefined
    return { scenario, events, checkpointSignalIdentity, idempotent, error,
      attempts: report.attempts.map(({ attemptId: _attemptId, spanId: _spanId, startedAt: _start, endedAt: _end, ...row }) => row),
      report: { status: report.status, dispatchState: report.dispatchState, coverage: report.coverage,
        reported: report.reported, delivery: report.delivery, durationMs: report.durationMs, firstOutputMs: report.firstOutputMs } }
  } finally {
    time.mockRestore()
  }
}

it('replays TypeScript provider attempt accounting, including audit failure and late usage', async () => {
  const rows = []
  for (const scenario of scenarios) rows.push(await record(scenario))
  const fixture = new URL('../fixtures/parity/runtime/model-call-attempts.json', import.meta.url)
  expect(JSON.parse(JSON.stringify(rows))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
