import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import {
  backoffDelayMs, isRetryable, ModelAdapter, ModelError, resolveRetryPolicy, withRetry,
  type ModelInvocationContext, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { retryAfterMs } from '@alvin0/ai-agent-sdk-provider-http'

const file = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'retry_scheduling.json')
const backoff = { initialDelayMs: 2, maxDelayMs: 8, jitterRatio: 0 }
const policy = { mode: 'normal' as const, maxRetries: 2, retryableCodes: ['SERVER'], backoff }

function dates() {
  const now = vi.spyOn(Date, 'now').mockReturnValue(784_111_770_000)
  try {
    return [
      'Sunday, 06-Nov-94 08:49:37 GMT', 'Sun Nov  6 08:49:37 1994', '1994-11-06T08:49:37.125Z',
      'Sun, 06 Nov 1994 10:49:37 +0200', '1994-11-06T04:49:37-04:00', 'today',
    ].map(date => {
      // Legacy asctime has no offset. Date.parse uses the process's local time.
      now.mockReturnValue(date.startsWith('Sun Nov') ? new Date(1994, 10, 6, 8, 49, 30).getTime() : 784_111_770_000)
      return [date, retryAfterMs(date) ?? null]
    })
  } finally { now.mockRestore() }
}

async function trace(hung: boolean) {
  const events: unknown[] = []
  const model = new class extends ModelAdapter {
    override stream() {
      const iterator = (async function* (): AsyncGenerator<StreamChunk> {
        events.push('open')
        throw new ModelError('retry', 'SERVER')
      })()
      iterator.return = () => {
        events.push('close')
        if (hung) return new Promise(() => {})
        return Promise.resolve({ done: true, value: undefined })
      }
      return iterator
    }
  }()
  const retry = withRetry(model, {
    policy, teardownTimeoutMs: 12,
    onRetry(event) { events.push(['retry', event.attempt]) },
  })
  const context = { recordProviderRetry(event) { events.push(event) } } as ModelInvocationContext
  try {
    for await (const chunk of retry.stream({ provider: 'p', model: 'm', messages: [] }, context)) {
      if (chunk.type === 'finish' && chunk.reason.kind === 'error') {
        events.push([chunk.reason.failure.code, chunk.reason.failure.message])
      } else events.push(chunk.type)
    }
  } catch (error) {
    if (!(error instanceof ModelError)) throw error
    events.push([error.code, error.message])
  }
  return events
}

async function explicitClose() {
  const events: string[] = []
  const model = new class extends ModelAdapter {
    override stream() {
      const iterator = (async function* (): AsyncGenerator<StreamChunk> {
        yield { type: 'text-delta', index: 0, text: 'visible' }
      })()
      iterator.return = () => {
        events.push('close')
        return new Promise(() => {})
      }
      return iterator
    }
  }()
  const retry = withRetry(model, { policy, teardownTimeoutMs: 12 })
  const stream = retry.stream({ provider: 'p', model: 'm', messages: [] })[Symbol.asyncIterator]()
  await stream.next()
  try { await stream.return?.() }
  catch (error) {
    if (!(error instanceof ModelError)) throw error
    events.push(error.code, error.message)
  }
  return events
}

it('closes each attempt before scheduling telemetry and onRetry, with bounded teardown', async () => {
  const resolved = resolveRetryPolicy(policy, 'policy')
  const rows = {
    closed: await explicitClose(),
    resolved, eligible: [0, 1, 2].map(n => isRetryable(resolved, 'SERVER', n)),
    waits: [1, 2, 3, 4].map(n => backoffDelayMs(resolved, n, () => 0.25)),
    dates: dates(), trace: await trace(false), hung: await trace(true),
  }
  expect(rows).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
