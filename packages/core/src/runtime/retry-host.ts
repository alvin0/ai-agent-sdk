import { ModelAdapter, type PreparedAdapterCall } from '../contract/adapter.ts'
import type { GenerateOptions } from '../contract/generate-options.ts'
import type { ModelInfo, ResolvedModelInfo } from '../contract/model-info.ts'
import {
  resolveRetryPolicy,
  type ResolvedRetryPolicy,
} from '../contract/retry-policy.ts'
import type { ModelFailure } from '../errors/failure.ts'
import { MODEL_ERROR_CODES } from '../errors/model-error.ts'
import type { StreamChunk } from '../stream/chunk.ts'
import type { ModelInvocationContext } from '../observation/report.ts'
import { RetryAttemptRunner } from './retry-attempt-host.ts'

import type { WithRetryOptions } from './with-retry.ts'
import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { leafPolicy } from '../internal/rust-host/leaf.ts'

/** Sleep, resolving early and reporting false if the signal aborts first. */
function cancellableDelay(delayMs: number, signal?: AbortSignal): Promise<boolean> {
  if (signal?.aborted === true) return Promise.resolve(false)
  return new Promise((resolve) => {
    const onAbort = (): void => {
      clearTimeout(timer)
      resolve(false)
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort)
      resolve(true)
    }, delayMs)
    signal?.addEventListener('abort', onAbort, { once: true })
  })
}

interface RetryWait {
  attempt: number
  nextAttemptNumber: number
  delayMs: number
}

function retryDecision(input: {
  policy: ResolvedRetryPolicy
  options: GenerateOptions
  failure: ModelFailure
  retries: number
  random: () => number
}): Extract<StreamChunk, { type: 'finish' }> | ({ type: 'retry' } & RetryWait) {
  const { policy, options, failure, retries, random } = input
  const aborted = options.signal?.aborted === true
  const always = policy.mode === 'always'
  const matches = !always && policy.retryableCodes.includes(failure.code)
  const verdict = requireRustRuntime().coreJsGlue('retryPolicy', [
    'schedule', policy, failure, retries, aborted, always, matches,
    policy.mode === 'always' ? 0 : policy.maxRetries, random,
  ]) as 'error' | 'aborted' | RetryWait
  if (typeof verdict === 'string') return { type: 'finish', reason: { kind: verdict, failure } }
  return { type: 'retry', ...verdict }
}

class RetryingAdapter extends ModelAdapter {
  private readonly inner: ModelAdapter
  private readonly options: WithRetryOptions

  // Explicit fields rather than constructor parameter properties: Node's
  // strip-only TypeScript mode rejects those, and this package is meant to run
  // under `node file.ts` without a build step.
  constructor(inner: ModelAdapter, options: WithRetryOptions) {
    super()
    this.inner = inner
    this.options = options
  }

  override providerInfo(provider: string): ReturnType<ModelAdapter['providerInfo']> {
    return this.inner.providerInfo(provider)
  }

  override providerRetryPolicy(provider: string): ResolvedRetryPolicy | undefined {
    return this.inner.providerRetryPolicy(provider)
  }

  override listModels(provider: string): Promise<readonly ModelInfo[]> {
    return this.inner.listModels(provider)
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
    const prepared = await this.inner.prepareCall(provider, model, signal, context)
    const policy = this.policyFor(provider)
    return {
      model: prepared.model,
      // Retries reuse the SAME prepared generation. Re-preparing mid-retry could
      // pair a fresh endpoint with capabilities resolved against the old one,
      // which is exactly what the prepare/dispatch binding exists to prevent.
      stream: (options, invocation = context) => this.retryStream(options, request => prepared.stream(request,
        invocation), policy, invocation),
    }
  }

  stream(options: GenerateOptions, context?: ModelInvocationContext): AsyncIterable<StreamChunk> {
    return this.retryStream(
      options,
      request => this.inner.stream(request, context),
      this.policyFor(options.provider),
      context,
    )
  }

  private policyFor(provider: string): ResolvedRetryPolicy {
    if (this.options.policy !== undefined) {
      return resolveRetryPolicy(this.options.policy, `withRetry("${provider}").policy`)
    }
    return this.inner.providerRetryPolicy(provider)
      ?? resolveRetryPolicy(undefined, `withRetry("${provider}").policy`)
  }

  private async * retryStream(
    options: GenerateOptions,
    dispatch: (request: GenerateOptions) => AsyncIterable<StreamChunk>,
    policy: ResolvedRetryPolicy,
    context?: ModelInvocationContext,
  ): AsyncGenerator<StreamChunk> {
    if (policy.mode === 'always') {
      const failure = leafPolicy<ModelFailure | null>('retrySignal', options.signal !== undefined)
      if (failure) {
        yield { type: 'finish', reason: { kind: 'error', failure } }
        return
      }
    }
    const random = this.options.random ?? Math.random
    let retries = 0

    const runner = new RetryAttemptRunner(this.options)
    while (true) {
      // Schedule in the turn that finishes teardown, before yielding back to
      // the outer generator. A listener can cancel the wait in the next turn.
      const attempt = yield* runner.runAttempt(options, dispatch, failure => {
        const decision = retryDecision({ policy, options, failure, retries, random })
        if (decision.type === 'finish') return { kind: 'finish', chunk: decision }
        const { delayMs } = decision
        retries = decision.attempt
        this.observeRetry({ options, context, policy, failure, wait: decision })
        return { kind: 'wait', ready: cancellableDelay(delayMs, options.signal) }
      })
      if (attempt.kind === 'forward') {
        yield* attempt.chunks
        return
      }
      if (attempt.kind === 'finish') {
        yield attempt.chunk
        return
      }
      if (!await attempt.ready) {
        yield {
          type: 'finish',
          reason: {
            kind: 'aborted',
            failure: {
              message: 'model call aborted while waiting to retry',
              code: MODEL_ERROR_CODES.ABORTED,
            },
          },
        }
        return
      }
    }
  }

  private observeRetry(input: {
    options: GenerateOptions
    context: ModelInvocationContext | undefined
    policy: ResolvedRetryPolicy
    failure: ModelFailure
    wait: RetryWait
  }): void {
    const { options, context, policy, failure, wait } = input
    const { attempt, nextAttemptNumber, delayMs } = wait
    context?.recordProviderRetry?.({
      nextAttemptNumber,
      delayMs,
      failureCode: failure.code,
    })
    try {
      this.options.onRetry?.({
        provider: options.provider,
        attempt,
        maxRetries: policy.mode === 'normal' ? policy.maxRetries : undefined,
        failure,
        delayMs,
      })
    } catch {
      // Metrics/logging observers do not own request availability.
    }
  }
}

export function retryAdapter(adapter: ModelAdapter, options: WithRetryOptions): ModelAdapter {
  return new RetryingAdapter(adapter, options)
}
