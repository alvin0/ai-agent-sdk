import { resolveRetryPolicy, type ResolvedRetryPolicy } from '../../contract/retry-policy.ts'
import { EmbeddingError } from '../../embedding/errors.ts'
import type { EmbeddingBatchRequest } from '../../embedding/request.ts'
import type { EmbeddingBatchResult } from '../../embedding/result.ts'
import { requireEmbeddingRuntime } from '../../embedding/rust.ts'
import { normalizeModelFailure } from '../../errors/failure.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { ModelInvocationContext } from '../../observation/report.ts'
import type { DispatchState } from '../../observation/usage.ts'
import { providerError, wait } from './call-batch.ts'
import { type Fault, retryFields } from './call-packet.ts'
import { embeddingFault } from './input-host.ts'
import type {
  BatchState, EmbeddingAttemptRecord, EmbeddingBatchDispatcher, EmbeddingBatchOutcome,
  EmbeddingRetryLedger, EmbeddingRetryOptions,
} from './retry-types.ts'
import { embeddingState } from './state.ts'
import { captureRequestIndexes, observeEmbeddingContext } from './vector-projection.ts'

const pending: BatchState = Object.freeze({ phase: 'pending' })
type Decision = { fault: Fault } | { send: true } | { draw: true } | { delay: number } | { retryable: boolean }
type Failure = {
  policy: ReturnType<typeof retryFields>
  attempt: number
  code: string
  requested: number | undefined
  draw?: number
}

interface Job {
  batchIndex: number
  request: EmbeddingBatchRequest
  context: ModelInvocationContext | undefined
  succeeded: boolean
  save(event: string, state: BatchState): void
}

interface Runtime {
  dispatcher: EmbeddingBatchDispatcher
  options: EmbeddingRetryOptions
  policy: ResolvedRetryPolicy
  random: () => number
  sleep: typeof wait
}

// Standalone ledger clients own their request and do not opt in to logical call validation.
class Attempt {
  private readonly flow = new (requireEmbeddingRuntime().EmbeddingFlow)()
  private readonly records: EmbeddingAttemptRecord[] = []
  private indexes: readonly number[] = []
  private dispatch: DispatchState | undefined

  constructor(private readonly runtime: Runtime, private readonly job: Job) {}

  private resume(failure?: Failure, interrupted = false) {
    const { batchIndex, succeeded, request } = this.job
    const cancelled = this.runtime.options.signal?.aborted === true || request.signal?.aborted === true
    const packet = { batch: String(batchIndex), succeeded, cancelled, interrupted, failure }
    return JSON.parse(this.flow.recover(JSON.stringify(packet))) as Decision
  }

  private context() {
    this.dispatch = undefined
    const { context } = this.job
    const start = context?.startProviderAttempt
    if (!context || !start) return context
    return observeEmbeddingContext(context, start, state => { this.dispatch = state as DispatchState })
  }

  private outcome(state: BatchState, result?: EmbeddingBatchResult): EmbeddingBatchOutcome {
    return Object.freeze({
      batchIndex: this.job.batchIndex, itemIndexes: this.indexes, state,
      attempts: this.records.length, attemptRecords: Object.freeze([...this.records]),
      ...result?.usage === undefined ? {} : { usage: result.usage },
      ...result?.providerRequestId === undefined ? {} : { providerRequestId: result.providerRequestId },
      warnings: Object.freeze([...result?.warnings ?? []]),
    })
  }

  private stop(error: EmbeddingError, retryable: boolean, dispatch: DispatchState) {
    const state = Object.freeze({ phase: 'failed' as const, error, retryable, dispatch })
    this.job.save('batchFailed', state)
    return this.outcome(state)
  }

  private rejected(fault: Fault, dispatch: DispatchState, cause?: unknown) {
    const { provider, model } = this.job.request
    const { code, message } = fault
    if (fault.kind === 'configuration') throw new EmbeddingError(message, code, { provider, model })
    const error = new EmbeddingError(message, code, {
      provider, model, itemIndexes: [...this.indexes], ...fault.kind === 'wait' ? { cause } : {},
    })
    return this.stop(error, false, dispatch)
  }

  private success(result: EmbeddingBatchResult, attempt: number) {
    this.records.push(Object.freeze({ attempt, outcome: 'success', dispatch: this.dispatch ?? 'sent' }))
    const state = Object.freeze({ phase: 'succeeded' as const, vectors: result.vectors })
    this.job.save('batchComplete', state)
    return this.outcome(state, result)
  }

  private notify(attempt: number, failureCode: string, dispatch: DispatchState, delayMs: number) {
    const { options, policy } = this.runtime
    const { context, request, batchIndex } = this.job
    context?.recordProviderRetry?.({ nextAttemptNumber: attempt + 1, delayMs, failureCode })
    try {
      options.onRetry?.({
        provider: request.provider, model: request.model, batchIndex, attempt,
        maxRetries: policy.mode === 'normal' ? policy.maxRetries : undefined, failureCode, dispatch, delayMs,
      })
    } catch { /* A failed notification does not cancel the timer. */ }
  }

  private async failure(cause: unknown, attempt: number) {
    const { policy, random, sleep, options } = this.runtime
    const { request } = this.job
    const failure = normalizeModelFailure(cause)
    const dispatch = this.dispatch ?? 'unknown'
    this.records.push(Object.freeze({ attempt, outcome: 'failure', dispatch, failureCode: failure.code }))
    const error = providerError(cause, failure, request)
    const facts = { policy: retryFields(policy), attempt, code: failure.code, requested: failure.providerRetryAfterMs }
    let decision = this.resume(facts)
    if ('draw' in decision) decision = this.resume({ ...facts, draw: random() })
    if ('retryable' in decision) return this.stop(error, decision.retryable, dispatch)
    if (!('delay' in decision)) throw new Error('Unexpected embedding retry receipt')
    this.notify(attempt, failure.code, dispatch, decision.delay)
    if (await sleep(decision.delay, options.signal ?? request.signal)) return
    const interrupted = this.resume(undefined, true)
    if ('fault' in interrupted) return this.rejected(interrupted.fault, dispatch, cause)
    throw new Error('Unexpected embedding interruption receipt')
  }

  async run() {
    const { request, save } = this.job
    try {
      if (!this.job.succeeded) this.indexes = Object.freeze(captureRequestIndexes(request))
      for (;;) {
        const decision = this.resume()
        if ('fault' in decision) {
          return this.rejected(decision.fault, this.records.length ? 'unknown' : 'not-sent')
        }
        const attempt = this.records.length + 1
        save('batchStarted', Object.freeze({ phase: 'in-flight', attempt }))
        const context = this.context()
        let result: EmbeddingBatchResult
        try {
          result = await this.runtime.dispatcher.embedBatch(request, context)
        } catch (cause) {
          const outcome = await this.failure(cause, attempt)
          if (outcome) return outcome
          continue
        }
        return this.success(result, attempt)
      }
    } finally {
      this.flow.free?.()
    }
  }
}

export function embeddingRetryLedger(dispatcher: EmbeddingBatchDispatcher,
  options: EmbeddingRetryOptions = {}): EmbeddingRetryLedger {
  const policy = options.policy ?? resolveRetryPolicy(undefined, 'embedding.retryPolicy')
  compositionPolicy('embeddingRetryOptions', { mode: policy.mode, signal: options.signal !== undefined },
    undefined, embeddingFault)
  const runtime = { dispatcher, options, policy, random: options.random ?? Math.random, sleep: options.sleep ?? wait }
  const objects = new Map<number, BatchState>()
  const apply = embeddingState()
  return {
    stateOf(index) { return objects.get(apply<number>('batchSlot', String(index))) ?? pending },
    states() {
      const rows = apply<[string, number][]>('batchSlots')
      return new Map(rows.map(([index, slot]) => [Number(index), objects.get(slot)!]))
    },
    dispatch(batchIndex, request, context = options.context) {
      const id = apply<number>('batchReserve', String(batchIndex))
      return new Attempt(runtime, {
        batchIndex, request, context, succeeded: apply<boolean>('batchSucceeded', id),
        save(event, state) { apply(event, id); objects.set(id, state) },
      }).run()
    },
  }
}
