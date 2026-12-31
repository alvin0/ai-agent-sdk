import {
  createTextMessage,
  ModelAdapter,
  ModelRegistry,
  withRetry,
  type GenerateOptions,
  type ModelInfo,
  type ModelInvocationContext,
  type ObservationEvent,
  type ProviderAttemptHandle,
  type ProviderInfo,
  type ResolvedModelInfo,
  type ResolvedRetryPolicy,
  type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import type {
  EndProviderAttemptInput,
  PreparedAdapterCall,
} from '@alvin0/ai-agent-sdk-core/provider'
import { describe, expect, it } from 'vitest'
import {
  copilotAdapter,
  memoryCopilotCredentialStore,
} from '../../packages/provider-copilot/src/index.ts'
import {
  AUTH_FILE, MODEL_ID, REQUEST, RUNS, type SurfaceSpy, attemptRecords, checkStarts, drain, expectedDispatchState,
  intBetween, optionReads, recordingPort, rngOf, scriptOf, surfaceSpy,
} from './copilot-attempt-fixture'

// ---------------------------------------------------------------------------
// The raw-invocation lens
// ---------------------------------------------------------------------------

/** Raw counts of what the adapter did to the attempt mechanism. */
interface RawAttemptCounts {
  /** One entry per `startProviderAttempt` the adapter invoked. */
  started: number
  /** How many times `end` was invoked on each handle, in start order. */
  readonly closes: number[]
}

/**
 * A decorator adapter that swaps the context for one whose attempt mechanism is
 * counted, then delegates everything else.
 *
 * It sits BELOW `withRetry`, so it sees each physical attempt separately, and
 * ABOVE the Copilot adapter, so what it counts is what the adapter actually did
 * rather than what core retained.
 */
class CountingAttemptAdapter extends ModelAdapter {
  private readonly inner: ModelAdapter
  private readonly counts: RawAttemptCounts

  constructor(inner: ModelAdapter, counts: RawAttemptCounts) {
    super()
    this.inner = inner
    this.counts = counts
  }

  override providerInfo(provider: string): ProviderInfo {
    return this.inner.providerInfo(provider)
  }

  override providerRetryPolicy(provider: string): ResolvedRetryPolicy | undefined {
    return this.inner.providerRetryPolicy(provider)
  }

  override listModels(provider: string, signal?: AbortSignal): Promise<readonly ModelInfo[]> {
    return this.inner.listModels(provider, signal)
  }

  override resolveModel(
    provider: string,
    model: string,
    signal?: AbortSignal,
  ): Promise<ResolvedModelInfo> {
    return this.inner.resolveModel(provider, model, signal)
  }

  override async prepareCall(
    provider: string,
    model: string,
    signal?: AbortSignal,
    context?: ModelInvocationContext,
  ): Promise<PreparedAdapterCall> {
    const prepared = await this.inner.prepareCall(provider, model, signal, this.wrap(context))
    // The dispatch context arrives LATER than the prepare context — the registry
    // prepares once and dispatches with the model call's own context — so the
    // wrap has to happen on both, or the lens sees nothing.
    return {
      model: prepared.model,
      stream: (options, invocation) => prepared.stream(options, this.wrap(invocation)),
    }
  }

  override stream(
    options: GenerateOptions,
    context?: ModelInvocationContext,
  ): AsyncIterable<StreamChunk> {
    return this.inner.stream(options, this.wrap(context))
  }

  private wrap(context?: ModelInvocationContext): ModelInvocationContext | undefined {
    if (context?.startProviderAttempt === undefined) return context
    const start = context.startProviderAttempt.bind(context)
    const counts = this.counts
    return {
      ...context,
      startProviderAttempt: async (input, signal): Promise<ProviderAttemptHandle> => {
        const handle = await start(input, signal)
        const slot = counts.started
        counts.started += 1
        counts.closes[slot] = 0
        return Object.freeze({
          ...handle,
          end: (endInput: EndProviderAttemptInput) => {
            counts.closes[slot] = (counts.closes[slot] ?? 0) + 1
            return handle.end(endInput)
          },
        })
      },
    }
  }
}

// ---------------------------------------------------------------------------
// Runtime assembly
// ---------------------------------------------------------------------------

/**
 * One registry over the Copilot adapter, with retries and a recording port.
 *
 * `models` is supplied so discovery never runs: a catalog fetch is a dispatch
 * that is NOT an attempt, and this property counts dispatches.
 */
function runtimeOf(
  spy: SurfaceSpy,
  maxRetries: number,
  counts: RawAttemptCounts,
): { registry: ModelRegistry; events: ObservationEvent[] } {
  const observed = recordingPort()
  const adapter = copilotAdapter({
    authStore: memoryCopilotCredentialStore(AUTH_FILE),
    models: [{ id: MODEL_ID, contextWindow: 128_000, maxTokens: 4_096 }],
    fetch: spy.impl,
    requestTimeoutMs: 5_000,
  })
  const registry = new ModelRegistry({ observation: observed.port })
  registry.registerAdapter(['copilot'], withRetry(new CountingAttemptAdapter(adapter, counts), {
    policy: {
      mode: 'normal',
      maxRetries,
      retryableCodes: ['RATE_LIMIT', 'SERVER', 'TIMEOUT', 'TRANSPORT', 'EMPTY_RESPONSE'],
      backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 },
    },
    random: () => 0,
  }))
  return { registry, events: observed.events }
}


// ---------------------------------------------------------------------------
// Property 51
// ---------------------------------------------------------------------------

type AttemptReport = Awaited<ReturnType<ModelRegistry['stream']>['report']>

function checkAttempts(spy: SurfaceSpy, report: AttemptReport, ends: ObservationEvent[], trace: string) {
  const dispatched = spy.dispatches.length
  // The dispatchState of each closed record follows the position of that
  // step's failure: a transport failure has no response, so nothing can be
  // claimed beyond `unknown`.
  const expectedStates = spy.dispatches.map(expectedDispatchState)
  expect(ends.map(event => event.data['dispatchState']), `${trace}: end dispatch states`)
    .toEqual(expectedStates)
  expect(
    report.attempts.map(attempt => attempt.dispatchState),
    `${trace}: reported dispatch states`,
  ).toEqual(expectedStates)

  // A status-bearing step carries its HTTP status; a transport failure cannot.
  for (const [index, step] of spy.dispatches.entries()) {
    const at = `${trace} attempt ${String(index)}`
    const attempt = report.attempts[index]
    expect(attempt?.attemptNumber, at).toBe(index + 1)
    // A response carries its status into the record; a transport failure has
    // no status to carry, which is the same distinction `dispatchState` makes.
    if (step.kind === 'throw') expect(attempt?.httpStatus, at).toBeUndefined()
    else expect(attempt?.httpStatus, at).toBe(step.kind === 'status' ? step.status : 200)
    const terminal = index === dispatched - 1
    expect(attempt?.status, at).toBe(step.kind === 'stream' ? 'success' : 'error')
    // Only the last attempt may have succeeded; a retried one failed.
    if (!terminal) expect(step.kind, at).not.toBe('stream')
  }
}

describe('Feature: github-copilot-provider, Property 51: Số bản ghi attempt bằng số `Provider_Attempt`', () => {
  it('records each HTTP dispatch exactly once and locates the failure by dispatch state', async () => {
    for (let seed = 1; seed <= RUNS; seed += 1) {
      const rng = rngOf(seed)
      const script = scriptOf(rng)
      const spy = surfaceSpy()
      const counts: RawAttemptCounts = { started: 0, closes: [] }
      const runtime = runtimeOf(spy, script.maxRetries, counts)
      spy.script(script.steps)
      const trace = `seed ${String(seed)} steps `
        + script.steps.map(step => step.kind === 'status' ? String(step.status) : step.kind).join(',')

      const handle = runtime.registry.stream(REQUEST)
      await drain(handle)
      const report = await handle.report

      // The independent count: every dispatch the surface actually received.
      const dispatched = spy.dispatches.length
      expect(dispatched, `${trace}: dispatches`).toBe(script.steps.length)
      expect(spy.exchanges(), `${trace}: exchanges are not attempts`).toBe(1)

      const records = attemptRecords(runtime.events)
      const starts = records.filter(event => event.phase === 'start')
      const ends = records.filter(event => event.phase === 'end')
      expect(starts, `${trace}: one start record per dispatch`).toHaveLength(dispatched)
      expect(ends, `${trace}: one end record per dispatch`).toHaveLength(dispatched)
      expect(report.attempts, `${trace}: reported attempts`).toHaveLength(dispatched)

      // Closed exactly once: distinct attempt identities, and — through the lens
      // core's dedup hides — exactly one raw `end` per handle.
      const attemptIds = new Set(ends.map(event => event.correlation.attemptId))
      expect(attemptIds.size, `${trace}: distinct closed attempts`).toBe(dispatched)
      expect(counts.started, `${trace}: raw starts`).toBe(dispatched)
      expect(counts.closes, `${trace}: raw closes`).toEqual(Array.from({ length: dispatched }, () => 1))

      checkStarts(starts, trace, dispatched)

      checkAttempts(spy, report, ends, trace)
    }
  }, 20_000)

  it('keeps the ledger balanced across a sequence of logical calls on one route', async () => {
    // "Một chuỗi lời gọi": the counters must not drift between calls, and each
    // call's attempt numbers must restart at 1 while the credential is exchanged
    // once for the whole sequence.
    for (let seed = 1; seed <= 100; seed += 1) {
      const rng = rngOf(seed + 1_000)
      const calls = intBetween(rng, 2, 4)
      const scripts = Array.from({ length: calls }, () => scriptOf(rng, false))
      const ceiling = Math.max(...scripts.map(script => script.maxRetries))
      const spy = surfaceSpy()
      const counts: RawAttemptCounts = { started: 0, closes: [] }
      const runtime = runtimeOf(spy, ceiling, counts)
      const trace = `seed ${String(seed)} calls ${String(calls)}`

      let dispatchedSoFar = 0
      let recordsSoFar = 0
      for (const [index, script] of scripts.entries()) {
        spy.script(script.steps)
        const handle = runtime.registry.stream(REQUEST)
        await drain(handle)
        const report = await handle.report
        const at = `${trace} call ${String(index)}`

        // This call's slice of each ledger.
        const dispatchedHere = spy.dispatches.length - dispatchedSoFar
        // The ceiling is shared, so a call whose script is shorter than the
        // ceiling still stops at its own terminal step.
        expect(dispatchedHere, `${at}: dispatches`).toBe(script.steps.length)
        const records = attemptRecords(runtime.events).slice(recordsSoFar)
        expect(records.filter(event => event.phase === 'start'), `${at}: starts`)
          .toHaveLength(dispatchedHere)
        expect(records.filter(event => event.phase === 'end'), `${at}: ends`)
          .toHaveLength(dispatchedHere)
        expect(report.attempts, `${at}: reported attempts`).toHaveLength(dispatchedHere)
        expect(report.attempts.map(attempt => attempt.attemptNumber), `${at}: numbering`)
          .toEqual(Array.from({ length: dispatchedHere }, (_, n) => n + 1))
        dispatchedSoFar += dispatchedHere
        recordsSoFar += records.length
      }

      expect(counts.started, `${trace}: raw starts total`).toBe(dispatchedSoFar)
      expect(counts.closes, `${trace}: raw closes total`)
        .toEqual(Array.from({ length: dispatchedSoFar }, () => 1))
      // One credential, one exchange, however many attempts it served.
      expect(spy.exchanges(), `${trace}: exchanges`).toBe(1)
    }
  }, 30_000) // Generated retries use real timers, including Windows timer granularity.

  it('captures one option snapshot and retains it across prepares', async () => {
    const spy = surfaceSpy()
    const reads: string[] = []
    const options = new Proxy({
      authStore: memoryCopilotCredentialStore(AUTH_FILE), models: [{ id: MODEL_ID }],
      requestTimeoutMs: 1000, maxResponseBytes: 4096, allowInsecureHttp: false, fetch: spy.impl,
    }, {
      get(target, key, receiver) {
        reads.push(String(key))
        return Reflect.get(target, key, receiver)
      },
    })
    const adapter = copilotAdapter(options)
    const expected = optionReads
    expect(reads).toEqual(expected)
    options.fetch = () => { throw new Error('late fetch mutation') }
    options.models = [{ id: 'late' }]
    await adapter.prepareCall('copilot', MODEL_ID)
    await adapter.prepareCall('copilot', MODEL_ID)
    expect(spy.exchanges()).toBe(1)
    expect(reads).toEqual(expected)
  })

  it('isolates nested construction and discards a failed capture without publishing state', async () => {
    const spy = surfaceSpy()
    const create = () => copilotAdapter({
      authStore: memoryCopilotCredentialStore(AUTH_FILE),
      models: [{ id: MODEL_ID }],
      fetch: spy.impl,
    })
    let nested: ReturnType<typeof create> | undefined
    const failure = new Error('nested capture')
    let caught: unknown
    try {
      copilotAdapter({
        authStore: memoryCopilotCredentialStore(),
        get baseUrl(): string {
          nested = create()
          throw failure
        },
      })
    } catch (error) {
      caught = error
    }
    expect(caught).toBe(failure)
    expect(nested).toBeDefined()
    expect(spy.exchanges()).toBe(0)
    await nested?.prepareCall('copilot', MODEL_ID)
    await create().prepareCall('copilot', MODEL_ID)
    expect(spy.exchanges()).toBe(2)
  })

  it('retains the prepared body across retries but gives each dispatch an independent lifetime', async () => {
    const spy = surfaceSpy()
    spy.script([{ kind: 'status', status: 503 }, { kind: 'stream' }, { kind: 'stream' }])
    const sends: RequestInit[] = []
    const adapter = copilotAdapter({
      authStore: memoryCopilotCredentialStore(AUTH_FILE),
      models: [{ id: MODEL_ID }],
      fetch: ((input, init) => {
        if (init?.method === 'POST') sends.push(init)
        return spy.impl(input, init)
      }) as typeof globalThis.fetch,
    })
    const first = await adapter.prepareCall('copilot', MODEL_ID)
    await expect(drain(first.stream(REQUEST))).rejects.toMatchObject({
      failure: { status: 503 }, cause: { failure: { status: 503 } },
    })
    await drain(first.stream(REQUEST))
    const second = await adapter.prepareCall('copilot', MODEL_ID)
    await drain(second.stream({ ...REQUEST, messages: [createTextMessage('another call')] }))
    expect(sends).toHaveLength(3)
    expect(typeof sends[0]?.body).toBe('string')
    expect(sends[1]?.body).toBe(sends[0]?.body)
    expect(sends[2]?.body).not.toBe(sends[0]?.body)
    expect(new Set(sends.map(send => send.signal)).size).toBe(3)
    expect(sends.every(send => send.signal?.aborted)).toBe(true)
    expect(spy.exchanges()).toBe(1)
  })

  it('records no attempt at all when the failure happens before dispatch', async () => {
    // An empty credential store fails in `auth.resolve`, which runs before the
    // attempt is admitted: zero dispatches, and therefore zero records. An
    // accounting that opened a record first would show a phantom attempt here.
    const spy = surfaceSpy()
    const observed = recordingPort()
    const adapter = copilotAdapter({
      authStore: memoryCopilotCredentialStore(),
      models: [{ id: MODEL_ID }],
      fetch: spy.impl,
    })
    const registry = new ModelRegistry({ observation: observed.port })
    registry.registerAdapter(['copilot'], adapter)

    const handle = registry.stream(REQUEST)
    const chunks = await drain(handle)
    const report = await handle.report

    expect(chunks.at(-1)?.type).toBe('finish')
    expect(spy.dispatches).toHaveLength(0)
    expect(spy.exchanges()).toBe(0)
    expect(attemptRecords(observed.events)).toHaveLength(0)
    expect(report.attempts).toHaveLength(0)
    expect(report.dispatchState).toBe('not-sent')
  })
})
