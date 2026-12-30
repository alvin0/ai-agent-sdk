import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { History, requestRetryHook } from '@alvin0/ai-agent-sdk-core/agent'
import { retryAfterMs } from '@alvin0/ai-agent-sdk-provider-http'

const folder = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(folder, 'request_policy.json')
const backoff = { initialDelayMs: 100, maxDelayMs: 1000, jitterRatio: 0.5 }
const snapshot = new History().snapshot()
const now = 1700000000000

interface Input {
  always?: boolean
  cap?: number
  code?: string
  consecutiveFailures?: number
  retries?: number
  requested?: number
  remaining?: number
  cancel?: 'before' | 'waiting'
}
const inputs: Input[] = [
  {}, { code: 'AUTH' }, { code: 'STEP_REJECTED', always: true }, { code: 'INVALID_TOOL_CALL', always: true },
  { code: 'CHECKPOINT_FAILED', always: true }, { cancel: 'before' }, { cancel: 'waiting' }, { requested: 50 },
  { requested: 500 }, { requested: 1100 }, { requested: 1100, always: true },
  { remaining: 50 }, { remaining: 100 }, { remaining: 101 }, { consecutiveFailures: 2, retries: 1 },
  { consecutiveFailures: 3, retries: 2 }, { consecutiveFailures: 1, retries: 5 }, { retries: 6 },
  { cap: 0 }, { cap: 1, retries: 1, always: true }, { code: 'AUTH', always: true }, { consecutiveFailures: 0 },
]

async function run(input: Input) {
  const abort = new AbortController()
  const calls: unknown[] = []
  if (input.cancel === 'before') abort.abort()
  const hook = requestRetryHook({
    policy: input.always ? { mode: 'always', backoff } : { mode: 'normal', maxRetries: 2, backoff },
    ...input.cap !== undefined && { maxRetriesPerTurn: input.cap },
    random: () => { calls.push('random'); return 0.5 },
    ...input.remaining !== undefined && { deadlineAt: () => { calls.push('deadline'); return now + input.remaining! } },
    async wait(delay) {
      calls.push({ delay })
      if (input.cancel === 'waiting') abort.abort()
    },
  })
  const failure = { code: input.code ?? 'SERVER', message: "down",
    ...input.requested !== undefined && { providerRetryAfterMs: input.requested } }
  const decision = await hook({
    turn: 1, step: 1, failure, consecutiveFailures: input.consecutiveFailures ?? 1,
    retries: input.retries ?? 0, signal: abort.signal, snapshot, emit: async () => undefined,
  })
  return { input, calls, decision }
}

it('matches request retry scheduling, deadline order, cancellation and HTTP retry-after', async () => {
  const clock = vi.spyOn(Date, 'now').mockReturnValue(now)
  try {
    const rows = []
    for (const input of inputs) rows.push(await run(input))
    const dates = [' 3 ', '0', '', 'invalid', 'Tue, 14 Nov 2023 22:13:23 GMT', 'Tue, 14 Nov 2023 22:13:18 GMT']
    const headers = dates.map(value => [value, retryAfterMs(value) ?? null])
    const report = { rows, headers }
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    clock.mockRestore()
  }
})
