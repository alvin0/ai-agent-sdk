/**
 * Property test for Copilot attempt accounting.
 *
 * Feature: github-copilot-provider — Property 51.
 *
 * **Validates: Requirements 14.1**
 *
 * A `Provider_Attempt` is defined by the requirements as ONE HTTP call to the
 * provider, retries included. So the property is an equality between two things
 * that are counted independently: how many times the injected `fetch` was
 * dispatched at the Copilot surface, and how many attempt-level observation
 * records the call produced. One record per dispatch, closed exactly once, with
 * a `dispatchState` that says where the failure landed.
 *
 * ## Why the real runtime rather than a hand-built context
 *
 * The records are not something this package writes: `copilotAdapter` is built on
 * `createRuntimeHttpProvider`, which calls `context.startProviderAttempt` and
 * `attempt.end` — the SDK's existing mechanism (Requirement 14.1). Counting them
 * therefore means running the real path: `ModelRegistry` opens the model call and
 * emits `sdk.provider.attempt` events into an `ObservationPort` this file keeps,
 * and `withRetry` produces the retries. A hand-rolled `startProviderAttempt`
 * double would count what this test told it to count.
 *
 * Retries live in `withRetry`, not in the adapter: one `stream()` call is one
 * physical attempt, and the decorator re-dispatches. That is exactly why the
 * property is worth stating — the ledger has to add up ACROSS the layer boundary,
 * with the attempt numbers of one logical call running 1..n without a gap.
 *
 * ## Two lenses, because one of them cannot see a double close
 *
 * `attempt.end` in core is idempotent: a second call returns the first report and
 * captures nothing. So "closed exactly once" is invisible from the event stream —
 * a provider closing twice would look identical. A decorator adapter therefore
 * sits between `withRetry` and the Copilot adapter and wraps the context, counting
 * RAW `startProviderAttempt` and `end` invocations before core's dedup sees them.
 * The event stream proves the accounting; the raw counters prove the adapter did
 * not close twice.
 *
 * Inputs come from a SEEDED mulberry32 generator rather than `Math.random`: the
 * repository carries no property-testing library, and a failure has to reproduce
 * from the printed seed. Same shape as `tests/unit/copilot-token-cache.spec.ts`.
 */

import {
  createCoreSpan, createTextMessage,
  type CaptureReceipt, type ObservationEvent, type ObservationPort, type StreamChunk, type GenerateOptions,
} from '@alvin0/ai-agent-sdk-core'
import type { CopilotAuthFile } from '../../packages/provider-copilot/src/index.ts'
import { expect } from 'vitest'

// ---------------------------------------------------------------------------
// Seeded generation
// ---------------------------------------------------------------------------

/** Number of generated cases; the spec floor is 100. */
export const RUNS = 110

/** mulberry32 — small, fast, and reproducible from a 32-bit seed. */
export function rngOf(seed: number): () => number {
  let state = seed >>> 0
  return () => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = state
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296
  }
}

type Rng = () => number

function intBelow(rng: Rng, bound: number): number {
  return Math.floor(rng() * bound)
}

export function intBetween(rng: Rng, low: number, highInclusive: number): number {
  return low + intBelow(rng, highInclusive - low + 1)
}

function pick<T>(rng: Rng, values: readonly T[]): T {
  const value = values[intBelow(rng, values.length)]
  if (value === undefined) throw new Error('empty choice list')
  return value
}

// ---------------------------------------------------------------------------
// The scripted outcome of one physical attempt
// ---------------------------------------------------------------------------

/**
 * What the surface does on one dispatch.
 *
 * The three kinds are the three POSITIONS a failure can occupy relative to the
 * dispatch, which is what `dispatchState` reports: `throw` fails with no response
 * ever arriving (`unknown` — the request may or may not have reached the server),
 * while a status and a stream both mean bytes came back (`sent`).
 */
type Step =
  /** A complete SSE stream: the attempt succeeds. */
  | { readonly kind: 'stream' }
  /** A non-2xx response: the attempt fails after dispatch. */
  | { readonly kind: 'status'; readonly status: number }
  /** The transport itself fails: no response, no status. */
  | { readonly kind: 'throw' }

/** Statuses the retry decorator will re-dispatch after. */
const RETRYABLE_STATUSES: readonly number[] = [429, 500, 502, 503]

/** A retryable step: something `withRetry` is willing to try again. */
function retryableStep(rng: Rng): Step {
  return rng() < 0.25
    ? { kind: 'throw' }
    : { kind: 'status', status: pick(rng, RETRYABLE_STATUSES) }
}

/**
 * A terminal step: the last physical attempt of a logical call.
 *
 * `exhausted` — a retryable status arriving with the retry budget already spent —
 * is only available when the budget is this call's own. In a sequence sharing one
 * policy the ceiling belongs to the longest script, so a retryable terminal would
 * be retried and the script would no longer describe the dispatches.
 */
function terminalStep(rng: Rng, allowExhausted: boolean): Step {
  const kinds = allowExhausted
    ? (['stream', 'permanent', 'exhausted'] as const)
    : (['stream', 'permanent'] as const)
  switch (pick<'stream' | 'permanent' | 'exhausted'>(rng, kinds)) {
    case 'stream': return { kind: 'stream' }
    // A status the decorator will not retry, so the call ends here.
    case 'permanent': return { kind: 'status', status: pick(rng, [400, 401, 403, 404] as const) }
    default: return retryableStep(rng)
  }
}

/** The dispatch state a step must be closed with. */
export function expectedDispatchState(step: Step): 'sent' | 'unknown' {
  return step.kind === 'throw' ? 'unknown' : 'sent'
}

/**
 * One logical call: its scripted attempts, and the retry ceiling that lets every
 * one of them run.
 *
 * `maxRetries` is `steps.length - 1` by construction, so the script and the
 * policy cannot disagree about how many dispatches are expected.
 */
interface Script {
  readonly steps: readonly Step[]
  readonly maxRetries: number
}

export function scriptOf(rng: Rng, allowExhausted = true): Script {
  const attempts = intBetween(rng, 1, 4)
  const steps: Step[] = []
  for (let index = 0; index < attempts - 1; index += 1) steps.push(retryableStep(rng))
  steps.push(terminalStep(rng, allowExhausted))
  return { steps, maxRetries: attempts - 1 }
}

// ---------------------------------------------------------------------------
// Wire doubles
// ---------------------------------------------------------------------------

const GITHUB_TOKEN = 'ghu_attemptAccountingLongLivedToken'

export const AUTH_FILE: CopilotAuthFile = Object.freeze({
  version: 1,
  github: Object.freeze({ token: GITHUB_TOKEN, scope: 'read:user' }),
  clientId: 'Iv1.attempt-accounting',
})

/** Chat-completions model id: no `/responses` prefix, so one endpoint is in play. */
export const MODEL_ID = 'gpt-4o'

/** A minimal but complete chat-completions stream: text, terminal finish, usage. */
const CHAT_OK: readonly string[] = [
  JSON.stringify({
    id: 'chatcmpl-attempts',
    object: 'chat.completion.chunk',
    created: 1_718_204_350,
    model: MODEL_ID,
    choices: [{ index: 0, delta: { role: 'assistant', content: 'hi' }, finish_reason: null }],
  }),
  JSON.stringify({
    id: 'chatcmpl-attempts',
    object: 'chat.completion.chunk',
    created: 1_718_204_350,
    model: MODEL_ID,
    choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
  }),
  JSON.stringify({
    id: 'chatcmpl-attempts',
    object: 'chat.completion.chunk',
    created: 1_718_204_350,
    model: MODEL_ID,
    choices: [],
    usage: { prompt_tokens: 11, completion_tokens: 2, total_tokens: 13 },
  }),
  '[DONE]',
]

function sseResponse(frames: readonly string[]): Response {
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      const encoder = new TextEncoder()
      for (const frame of frames) controller.enqueue(encoder.encode(`data: ${frame}\n\n`))
      controller.close()
    },
  })
  return new Response(body, { status: 200, headers: { 'content-type': 'text/event-stream' } })
}

/** The token exchange reply, with an expiry far enough out to never refresh. */
function exchangeResponse(): Response {
  const expiresAtSeconds = Math.floor(Date.now() / 1_000) + 86_400
  return new Response(
    JSON.stringify({
      token: `tid=attempts;exp=${String(expiresAtSeconds)}:signature`,
      expires_at: expiresAtSeconds,
    }),
    { status: 200, headers: { 'content-type': 'application/json' } },
  )
}

/**
 * The `fetch` double: one queue of scripted steps, and two separate counters.
 *
 * The exchange dispatch is counted apart from the surface dispatches on purpose.
 * A `Provider_Attempt` is a call to the Copilot API surface; the token exchange is
 * a `Copilot_Token_Exchange` and is accounted for by Property 52. Folding them
 * into one number would make this property pass or fail for the wrong reason.
 */
export interface SurfaceSpy {
  readonly impl: typeof globalThis.fetch
  /** One entry per dispatch at the Copilot surface, in order. */
  readonly dispatches: Step[]
  /** Token exchanges dispatched, which are not attempts. */
  readonly exchanges: () => number
  /** Queue the steps of the next logical call. */
  readonly script: (steps: readonly Step[]) => void
}

export function surfaceSpy(): SurfaceSpy {
  const dispatches: Step[] = []
  const queue: Step[] = []
  let exchanges = 0
  const impl = ((input: unknown): Promise<Response> => {
    const url = String(input)
    if (url.includes('/copilot_internal/v2/token')) {
      exchanges += 1
      return Promise.resolve(exchangeResponse())
    }
    const step = queue.shift()
    if (step === undefined) throw new Error(`unscripted dispatch to ${url}`)
    dispatches.push(step)
    if (step.kind === 'throw') {
      return Promise.reject(new TypeError('injected transport failure'))
    }
    if (step.kind === 'stream') return Promise.resolve(sseResponse(CHAT_OK))
    return Promise.resolve(new Response(
      JSON.stringify({ error: { message: 'scripted failure' } }),
      { status: step.status, headers: { 'content-type': 'application/json' } },
    ))
  }) as typeof globalThis.fetch
  return {
    impl,
    dispatches,
    exchanges: () => exchanges,
    script: (steps) => { queue.push(...steps) },
  }
}

// ---------------------------------------------------------------------------
// Observation double
// ---------------------------------------------------------------------------

function accepted(event: ObservationEvent): CaptureReceipt {
  return { eventId: event.eventId, status: 'accepted', durable: false, boundary: 'none' }
}

/** A port that retains every captured event, so records can be COUNTED. */
export function recordingPort(): { events: ObservationEvent[]; port: ObservationPort } {
  const events: ObservationEvent[] = []
  const port: ObservationPort = {
    mode: 'operational',
    openSpan: createCoreSpan,
    capture(event) {
      events.push(event)
      return accepted(event)
    },
  }
  return { events, port }
}

/** Attempt-level records only, in capture order. */
export function attemptRecords(events: readonly ObservationEvent[]): ObservationEvent[] {
  return events.filter(event => event.name === 'sdk.provider.attempt')
}

export const REQUEST: GenerateOptions = Object.freeze({
  provider: 'copilot',
  model: MODEL_ID,
  messages: [createTextMessage('hello')],
})

export async function drain(stream: AsyncIterable<StreamChunk>): Promise<StreamChunk[]> {
  const chunks: StreamChunk[] = []
  for await (const chunk of stream) chunks.push(chunk)
  return chunks
}

export function checkStarts(starts: ObservationEvent[], trace: string, dispatched: number) {
  // Numbered 1..n with no gap, across the retry boundary.
  expect(starts.map(event => event.data['attemptNumber']), `${trace}: attempt numbers`)
    .toEqual(Array.from({ length: dispatched }, (_, index) => index + 1))
  for (const record of starts) {
    expect(record.data['provider'], trace).toBe('copilot')
    expect(record.data['model'], trace).toBe(MODEL_ID)
    expect(record.data['method'], trace).toBe('POST')
    // Nothing is known to have been sent when the record OPENS.
    expect(record.data['dispatchState'], trace).toBe('not-sent')
  }
}

// Recorded by upgrade-provider-getters on 0.1.19, including absent options.
export const optionReads = [
  'authStore', 'endpointOverrides', 'responsesModelPrefixes', 'editorHeaders', 'maxCatalogBytes',
  'maxCatalogModels', 'maxCatalogChunks', 'catalogTimeoutMs', 'allowInsecureHttp', 'allowInsecureHttp', 'id',
  'tokenCache', 'githubApiBaseUrl', 'exchangeMarginMs', 'requestTimeoutMs', 'requestTimeoutMs',
  'maxResponseBytes', 'maxResponseBytes', 'maxResponseChunks', 'allowInsecureHttp', 'allowInsecureHttp',
  'fetch', 'fetch', 'dialect', 'onEndpointDecision', 'baseUrl', 'allowInsecureHttp', 'allowInsecureHttp',
  'dialect', 'models', 'models', 'catalogTtlMs', 'catalogStaleTtlMs', 'catalogFailureBackoffMs',
  'maxCatalogModels', 'maxCatalogBytes', 'defaultMaxTokens', 'defaultContextWindow', 'streamIdleTimeoutMs',
  'requestTimeoutMs', 'requestTimeoutMs', 'maxRequestBytes', 'maxResponseBytes', 'maxResponseBytes',
  'maxResponseChunks', 'maxSseEvents', 'maxSseEventChars', 'maxErrorBodyBytes', 'requestLoggerTimeoutMs',
  'retryPolicy', 'requestLogger', 'responseLogger', 'fetch', 'maxErrorBodyBytes',
]
