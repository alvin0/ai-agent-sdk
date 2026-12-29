import { afterEach, expect, it, vi } from 'vitest'
import { createManagedAgentTeam } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { createAgentRuntime, ModelAdapter, ModelRegistry, defineAgent,
  type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ModelInvocationContext } from '@alvin0/ai-agent-sdk-core'
import type { AgentEvent } from '@alvin0/ai-agent-sdk-core/agent'
import type { RunReport as Report } from '@alvin0/ai-agent-sdk-core'

afterEach(() => { vi.useRealTimers() })

interface Scenario { deadline: string; attempt: boolean; reported: boolean; closed?: boolean }
function charged(registry: ModelRegistry, message: string, idle = false) {
  const agent = defineAgent({ id: 'timeout-test', provider: 'test', model: 'm',
    mode: 'basic', maxTurns: 1, instructions: 'Answer.' })
  const session = agent.createSession({ registry, runtimeLimits: { teardownTimeoutMs: 10,
    ...idle ? { modelIdleTimeoutMs: 10 } : { modelTimeoutMs: 10 },
  } })
  return session.stream(message)
}

function blockedRegistry(scenario: Scenario) {
  let release!: () => void
  const blocked = new Promise<void>(resolve => { release = resolve })
  let attemptId: string | undefined
  class BlockedAdapter extends ModelAdapter {
    async * stream(options: GenerateOptions, context?: ModelInvocationContext): AsyncIterable<StreamChunk> {
      if (scenario.attempt) {
        context?.declareProviderAttemptAccounting?.()
        const attempt = await context?.startProviderAttempt?.({
          provider: 'test', model: 'm', method: 'POST', origin: 'https://example.test',
        }, options.signal)
        attemptId = attempt?.attemptId
        if (scenario.reported) {
          if (scenario.closed) attempt?.end({ status: 'success', dispatchState: 'sent',
            reported: { inputTokens: 3, outputTokens: 2, totalTokens: 5 }, usageFinal: true })
          yield { type: 'usage', usage: { inputTokens: 3, outputTokens: 2, totalTokens: 5 } }
        }
      }
      await blocked
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new BlockedAdapter())
  return { registry, release, attemptId: () => attemptId }
}

function assertIncompleteUsage(report: Report | undefined, scenario: Scenario, attemptId: string | undefined) {
  if (report === undefined) throw new Error('expected a bounded terminal accounting report')
  const coverage = scenario.reported ? 'partial' : 'missing'
  expect(report.usage.coverage).toMatchObject({ logicalCalls: 1, [coverage]: 1 })
  expect(report.usage.authoritative).toBe(false)
  expect(report.modelCalls).toHaveLength(1)
  expect(report.modelCalls[0]).toMatchObject({
    coverage, authoritative: false, provider: 'test', model: 'm',
  })
  if (scenario.attempt) {
    expect(attemptId).toBeDefined()
    expect(report.modelCalls[0]!.attempts[0]).toMatchObject({
      attemptId, origin: 'https://example.test', spanId: expect.stringMatching(/^[0-9a-f]{16}$/),
    })
  }
  if (scenario.reported) expect(report.usage.reported.totalTokens).toBe(5)
  else {
    expect(report.modelCalls[0]!.possiblyBilledAttemptsWithoutUsage).toBe(1)
    expect(report.usage.reported.totalTokens).toBeUndefined()
  }
}

it.each([
  { deadline: 'total', attempt: false, reported: false },
  { deadline: 'idle', attempt: false, reported: false },
  { deadline: 'total', attempt: true, reported: false },
  { deadline: 'total', attempt: true, reported: true, closed: true },
  { deadline: 'total', attempt: true, reported: true, closed: false },
])('bounds reports after timeout $deadline, attempt $attempt, usage $reported, closed $closed', async scenario => {
  vi.useFakeTimers()
  const fixture = blockedRegistry(scenario)
  const handle = charged(fixture.registry, 'bounded model timeout', scenario.deadline === 'idle')
  let terminal: Extract<AgentEvent, { type: 'turn-end' }> | undefined
  let completed = false
  const run = (async () => {
    for await (const event of handle) if (event.type === 'turn-end') terminal = event
    completed = true
  })()
  let completedBeforeRelease: boolean
  let report: Report | undefined
  try {
    await vi.advanceTimersByTimeAsync(100)
    completedBeforeRelease = completed
    if (completed) report = await handle.report
  } finally {
    fixture.release()
    await run
  }
  expect(completedBeforeRelease).toBe(true)
  expect(terminal?.outcome.reason).toMatchObject({
    kind: 'error', failure: { code: 'MODEL_TEARDOWN_TIMEOUT' },
  })
  assertIncompleteUsage(report, scenario, fixture.attemptId())
  expect(vi.getTimerCount()).toBe(0)
})

function usageEvidenceRegistry(retry: boolean, blocked: boolean, invalidTotal = false, text = false) {
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  class UsageAdapter extends ModelAdapter {
    override async *stream(_options: GenerateOptions, context?: ModelInvocationContext): AsyncIterable<StreamChunk> {
      context!.declareProviderAttemptAccounting!()
      const first = await context!.startProviderAttempt!({
        provider: 'test', model: 'm', method: 'POST', origin: 'https://example.test',
      })
      first.end({ status: 'success', dispatchState: 'sent', reported: { inputTokens: 3 }, usageFinal: false })
      yield { type: 'usage', usage: { inputTokens: 3, outputTokens: 2, totalTokens: invalidTotal ? 4 : 5 } }
      if (retry) {
        const second = await context!.startProviderAttempt!({
          provider: 'test', model: 'm', method: 'POST', origin: 'https://example.test',
        })
        yield { type: 'usage', usage: { inputTokens: 7, outputTokens: 4, totalTokens: 11 } }
        if (blocked) await pending
        second.end({ status: 'success', dispatchState: 'sent', reported: { inputTokens: 7 }, usageFinal: false })
      } else if (blocked) await pending
      if (text) yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  const adapter = new UsageAdapter()
  registry.registerAdapter(['test'], adapter)
  return { registry, adapter, release }
}

it.each([false, true])('supplements partial attempt usage on normal completion, retry %s', async retry => {
  const fixture = usageEvidenceRegistry(retry, false)
  const handle = fixture.registry.stream({ provider: 'test', model: 'm', messages: [] })
  for await (const _chunk of handle) { /* Consume the model call through its public entry point. */ }
  const report = await handle.report
  expect(report.reported).toEqual(retry
    ? { inputTokens: 10, outputTokens: 6, totalTokens: 16 }
    : { inputTokens: 3, outputTokens: 2, totalTokens: 5 })
  expect(report.attempts[0]!.reported).toEqual({ inputTokens: 3, outputTokens: 2, totalTokens: 5 })
  expect(report.coverage).toBe('partial')
})

it('preserves invalid stream usage evidence without deriving a replacement total', async () => {
  const fixture = usageEvidenceRegistry(false, false, true)
  const handle = fixture.registry.stream({ provider: 'test', model: 'm', messages: [] })
  for await (const _chunk of handle) { /* Consume the malformed usage report. */ }
  const report = await handle.report
  expect(report.reported).toEqual({ inputTokens: 3, outputTokens: 2 })
  expect(report.attempts[0]).toMatchObject({
    coverage: 'partial', reported: { inputTokens: 3, outputTokens: 2 }, error: { code: 'USAGE_INVALID' },
  })
  expect(report.error?.code).toBe('USAGE_INVALID')
  expect(report.authoritative).toBe(false)
})

function ambiguousUsageRegistry(blocked: boolean, invalidTotal: boolean) {
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  class AmbiguousAdapter extends ModelAdapter {
    override async *stream(_options: GenerateOptions, context?: ModelInvocationContext): AsyncIterable<StreamChunk> {
      context!.declareProviderAttemptAccounting!()
      const start = () => context!.startProviderAttempt!({
        provider: 'test', model: 'm', method: 'POST', origin: 'https://example.test',
      })
      const first = await start()
      first.end({ status: 'error', dispatchState: 'sent', reported: { inputTokens: 3 }, usageFinal: false })
      const second = await start()
      const third = await start()
      yield { type: 'usage', usage: { inputTokens: 7, outputTokens: 4, totalTokens: invalidTotal ? 10 : 11 } }
      if (blocked) await pending
      second.end({ status: 'success', dispatchState: 'sent' })
      third.end({ status: 'success', dispatchState: 'sent' })
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new AmbiguousAdapter())
  return { registry, release }
}

it.each([
  { blocked: false, invalidTotal: false },
  { blocked: true, invalidTotal: false },
  { blocked: false, invalidTotal: true },
  { blocked: true, invalidTotal: true },
])('keeps unassigned usage as lower bounds with multiple open attempts, %j', async scenario => {
  vi.useFakeTimers()
  const fixture = ambiguousUsageRegistry(scenario.blocked, scenario.invalidTotal)
  const handle = charged(fixture.registry, 'preserve unassigned usage')
  const run = (async () => {
    for await (const _event of handle) { /* Drain the session's real accounting events. */ }
  })()
  try {
    await vi.advanceTimersByTimeAsync(100)
    await run
    const report = await handle.report
    expect(report.usage.reported).toEqual(scenario.invalidTotal
      ? { inputTokens: 7, outputTokens: 4 }
      : { inputTokens: 7, outputTokens: 4, totalTokens: 11 })
    expect(report.usage.budgetTokens).toBe(11)
    expect(report.modelCalls[0]!.attempts.map(attempt => attempt.reported)).toEqual([{ inputTokens: 3 }, {}, {}])
    expect(report.modelCalls[0]!.possiblyBilledAttemptsWithoutUsage).toBe(2)
  } finally {
    fixture.release()
    await vi.advanceTimersByTimeAsync(1)
    await run
  }
  expect(vi.getTimerCount()).toBe(0)
})

it.each([false, true])('keeps known usage in timeout reports without counting overlap twice, retry %s', async retry => {
  vi.useFakeTimers()
  const fixture = usageEvidenceRegistry(retry, true)
  const handle = charged(fixture.registry, 'bounded usage evidence')
  const run = (async () => {
    for await (const _event of handle) { /* Drain the session's real accounting events. */ }
  })()
  try {
    await vi.advanceTimersByTimeAsync(100)
    await run
    const report = await handle.report
    expect(report.usage.reported).toEqual(retry
      ? { inputTokens: 10, outputTokens: 6, totalTokens: 16 }
      : { inputTokens: 3, outputTokens: 2, totalTokens: 5 })
    expect(report.usage.budgetTokens).toBe(retry ? 16 : 5)
    expect(report.modelCalls[0]!.coverage).toBe('partial')
  } finally {
    fixture.release()
    await vi.advanceTimersByTimeAsync(1)
    await run
  }
  expect(vi.getTimerCount()).toBe(0)
})

it('keeps a timed-out preparation from dispatching after the turn has finished', async () => {
  vi.useFakeTimers()
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  const dispatch = vi.fn()
  class PreparingAdapter extends ModelAdapter {
    override async prepareCall(...args: Parameters<ModelAdapter['prepareCall']>) {
      await pending
      return super.prepareCall(...args)
    }
    override async *stream(): AsyncIterable<StreamChunk> {
      dispatch()
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new PreparingAdapter())
  const handle = charged(registry, 'cancel model preparation')
  const run = (async () => {
    for await (const _event of handle) { /* Drain the session's real accounting events. */ }
  })()
  try {
    await vi.advanceTimersByTimeAsync(100)
    await run
    const report = await handle.report
    expect(report.modelCalls[0]).toMatchObject({
      dispatchState: 'not-sent', coverage: 'not-applicable', possiblyBilledAttemptsWithoutUsage: 0,
    })
  } finally {
    release()
    await vi.advanceTimersByTimeAsync(1)
    await run
  }
  expect(dispatch).not.toHaveBeenCalled()
  expect(vi.getTimerCount()).toBe(0)
})

it('does not prepare or dispatch a registry call whose signal was already aborted', async () => {
  const prepare = vi.fn()
  const dispatch = vi.fn()
  class PreparingAdapter extends ModelAdapter {
    override async prepareCall(...args: Parameters<ModelAdapter['prepareCall']>) {
      prepare()
      return super.prepareCall(...args)
    }
    override async *stream(): AsyncIterable<StreamChunk> {
      dispatch()
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new PreparingAdapter())
  const signal = AbortSignal.abort(new Error('cancelled before preparation'))
  const handle = registry.stream({ provider: 'test', model: 'm', messages: [], signal })
  const chunks: StreamChunk[] = []
  for await (const chunk of handle) chunks.push(chunk)
  expect(chunks).toMatchObject([{ type: 'finish', reason: { kind: 'aborted' } }])
  await expect(handle.report).resolves.toMatchObject({
    dispatchState: 'not-sent', coverage: 'not-applicable', possiblyBilledAttemptsWithoutUsage: 0,
  })
  const session = defineAgent({ id: 'usage', provider: 'test', model: 'm', instructions: 'answer',
    mode: 'basic' }).createSession({ registry })
  try {
    const stopped = session.stream('no dispatch', { signal })
    const failure = { name: 'AgentRunError', code: 'AGENT_RUN_FAILED', message: 'cancelled before preparation' }
    const events: string[] = []
    const read = async () => { for await (const event of stopped) events.push(event.type) }
    await Promise.all([
      expect(read()).rejects.toMatchObject(failure),
      expect(stopped.result).rejects.toMatchObject(failure),
    ])
    expect(events).toEqual(['agent-start', 'span-start', 'turn-start', 'span-end', 'turn-end', 'agent-end'])
    const report = await stopped.report
    expect(report.modelCalls).toEqual([])
    expect(report.usage).toMatchObject({
      reported: { inputTokens: 0, outputTokens: 0, totalTokens: 0 }, authoritative: true,
    })
  } finally { await session.close() }
  expect(prepare).not.toHaveBeenCalled()
  expect(dispatch).not.toHaveBeenCalled()
})

it.each([false, true])('charges the completed retry evidence through a session, retry %s', async retry => {
  const fixture = usageEvidenceRegistry(retry, false)
  const session = defineAgent({ id: 'usage', provider: 'test', model: 'm', instructions: 'answer',
    mode: 'basic', maxTurns: 1 }).createSession({ registry: fixture.registry })
  const handle = session.stream('normal completion')
  for await (const _event of handle) { /* Drain before reading the settled report. */ }
  const { usage, modelCalls } = await handle.report
  expect(usage.reported).toEqual(retry
    ? { inputTokens: 10, outputTokens: 6, totalTokens: 16 }
    : { inputTokens: 3, outputTokens: 2, totalTokens: 5 })
  expect(usage.budgetTokens).toBe(retry ? 16 : 5)
  expect(modelCalls[0]!.attempts[0]!.reported).toEqual({ inputTokens: 3, outputTokens: 2, totalTokens: 5 })
  expect(modelCalls[0]!.coverage).toBe('partial')
  await session.close()
})

it('retains valid buckets without deriving a discarded total in the session report', async () => {
  const fixture = usageEvidenceRegistry(false, false, true)
  const session = defineAgent({ id: 'usage', provider: 'test', model: 'm', instructions: 'answer',
    mode: 'basic', maxTurns: 1 }).createSession({ registry: fixture.registry })
  const handle = session.stream('malformed total')
  for await (const _event of handle) { /* Consume the malformed usage report. */ }
  const { usage, modelCalls } = await handle.report
  expect(usage.reported).toEqual({ inputTokens: 3, outputTokens: 2 })
  expect(modelCalls[0]!.attempts[0]!.reported).toEqual({ inputTokens: 3, outputTokens: 2 })
  expect(modelCalls[0]!.attempts[0]!.error?.code).toBe('USAGE_INVALID')
  expect(modelCalls[0]!.error?.code).toBe('USAGE_INVALID')
  expect(modelCalls[0]!.coverage).toBe('partial')
  expect(usage.authoritative).toBe(false)
  await session.close()
})

const retryTotals = { inputTokens: 10, outputTokens: 6, totalTokens: 16 }

it('charges physical retries once to the completed worker and its retained member', async () => {
  const { registry } = usageEvidenceRegistry(true, false, false, true)
  const agent = (id: string) => defineAgent({ id,
    instructions: 'Answer.', provider: 'test', model: 'm', mode: 'basic' })
  const team = createManagedAgentTeam({ registry, lead: agent('lead'), workerTemplate: agent('worker') })
  try {
    await team.spawn({ name: 'w', task: 'retry' })
    await team.whenQuiet()
    const member = () => team.snapshot().members.find(row => row.name === 'w')
    expect(member()?.usage).toMatchObject({ reported: retryTotals, budgetTokens: 16, authoritative: false })
    await team.closeWorker('w')
    expect(member()?.usage).toMatchObject({ reported: retryTotals, budgetTokens: 16, authoritative: false })
  } finally { await team.dispose() }
})

it('returns the same retry totals on the runtime response and the run report', async () => {
  const { adapter } = usageEvidenceRegistry(true, false, false, true)
  const provider = defineModelProviderPlugin({ id: 'test', family: 'fixture', displayName: 'Test',
    routes: ['test'], setup(host) { host.registerAdapter(adapter) } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  try {
    const agent = runtime.agent({ id: 'a', instructions: 'Answer.', model: { provider: 'test', id: 'm' } })
    const session = agent.createSession({})
    try {
      const answer = await session.run('retry')
      expect(answer.usage).toMatchObject({ reported: retryTotals, budgetTokens: 16, authoritative: false })
      expect(answer.report.usage).toEqual(answer.usage)
    } finally { await session.close() }
  } finally { await runtime.close() }
})

it('guards an explicit cumulative budget when usage has no unique attempt', async () => {
  const { registry } = ambiguousUsageRegistry(false, false)
  const session = defineAgent({ id: 'usage', provider: 'test', model: 'm', instructions: 'Answer.', mode: 'basic' })
    .createSession({ registry, runtimeLimits: { maxTotalTokens: 100 } })
  try {
    const response = await session.run('unknown usage')
    expect(response.outcome.reason).toMatchObject({ kind: 'usage-unavailable' })
    expect(response.report.usage.budgetTokens).toBe(11)
    expect(response.report.modelCalls[0]!.possiblyBilledAttemptsWithoutUsage).toBe(2)
  } finally { await session.close() }
})
