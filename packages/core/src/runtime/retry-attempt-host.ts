import type { GenerateOptions } from '../contract/generate-options.ts'
import { normalizeModelFailure, type ModelFailure } from '../errors/failure.ts'
import { MODEL_ERROR_CODES, ModelError } from '../errors/model-error.ts'
import type { StreamChunk } from '../stream/chunk.ts'
import { waitForSettlement } from '../async/settlement.ts'
import type { WithRetryOptions } from './with-retry.ts'

import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { leafPolicy } from '../internal/rust-host/leaf.ts'

type AttemptResult =
  | { kind: 'forward'; chunks: AsyncIterable<StreamChunk> }
  | { kind: 'retryable'; failure: ModelFailure }

export class RetryAttemptRunner {
  private readonly options: WithRetryOptions

  constructor(options: WithRetryOptions) {
    this.options = options
  }

  /**
   * Run one attempt, forwarding only provisional usage before committing content.
   *
   * Buffering is what makes retry safe: until the attempt either produces its
   * first non-progress chunk or fails, no content has been committed. Once that
   * chunk exists the attempt is no longer retryable, so it switches to
   * `forward` and streams the rest through untouched.
   */
  async *runAttempt(
    options: GenerateOptions,
    dispatch: (request: GenerateOptions) => AsyncIterable<StreamChunk>,
  ): AsyncGenerator<StreamChunk,
    | { kind: 'forward'; chunks: AsyncIterable<StreamChunk> }
    | { kind: 'retryable'; failure: ModelFailure }
  > {
    const cap = reasoningBufferCap(this.options.bufferReasoningPrefix)
    let iterator: AsyncIterator<StreamChunk>
    try {
      iterator = dispatch(options)[Symbol.asyncIterator]()
    } catch (error: unknown) {
      return { kind: 'retryable', failure: normalizeModelFailure(error) }
    }

    return yield* this.opening(iterator, cap)
  }

  private async *opening(
    iterator: AsyncIterator<StreamChunk>, cap: number,
  ): AsyncGenerator<StreamChunk, AttemptResult> {
    const held: StreamChunk[] = []
    const runtime = requireRustRuntime()
    const blocks = new Set<number>()
    while (true) {
      let next: IteratorResult<StreamChunk>
      try {
        next = yield* this.readProgress(iterator)
      } catch (error: unknown) {
        await this.close(iterator)
        return { kind: 'retryable', failure: normalizeModelFailure(error) }
      }
      const { kind, chunk } = firstChunk(next)
      const action = runtime.retryAttemptOpening(kind, cap > 0, held.length > 0)
      if (action === 0) return emptyAttempt()
      if (action === 1) {
        await this.close(iterator)
        return { kind: 'retryable', failure: errorFailure(chunk!) }
      }
      try {
        if (action !== 3 || !hold(chunk!, blocks, held.length, cap)) return this.forward(held, chunk, iterator)
        held.push(chunk!)
      } catch (error: unknown) {
        await this.close(iterator)
        return { kind: 'retryable', failure: normalizeModelFailure(error) }
      }
    }
  }

  private async *readProgress(
    iterator: AsyncIterator<StreamChunk>,
  ): AsyncGenerator<StreamChunk, IteratorResult<StreamChunk>> {
    let next = await iterator.next()
    while (!next.done && next.value.type === 'usage-progress') {
      let resumed = false
      try {
        yield next.value
        resumed = true
      } finally {
        if (!resumed) await this.close(iterator)
      }
      next = await iterator.next()
    }
    return next
  }

  private close(iterator: AsyncIterator<StreamChunk>): Promise<void> {
    return closeIterator(iterator, this.options.teardownTimeoutMs ?? 30_000)
  }

  private forward(
    held: readonly StreamChunk[],
    chunk: StreamChunk | undefined,
    iterator: AsyncIterator<StreamChunk>,
  ): AttemptResult {
    return {
      kind: 'forward',
      chunks: resume(held, chunk, iterator, this.options.teardownTimeoutMs ?? 30_000),
    }
  }

}

function positiveFinite(value: number, name: string): number {
  if (!Number.isFinite(value) || value <= 0) throw new RangeError(`${name} must be a positive finite number`)
  return value
}

function reasoningBufferCap(option: WithRetryOptions['bufferReasoningPrefix']): number {
  if (option === undefined || option === false) return 0
  const bound = option === true ? true : readBound(option)
  return leafPolicy<number>('retryBuffer', bound)
}

function readBound(option: { readonly maxChunks: number }): number | null {
  if (!Number.isSafeInteger(option.maxChunks) || option.maxChunks < 1) return null
  return option.maxChunks
}

function firstChunk(next: IteratorResult<StreamChunk>) {
  const chunk: StreamChunk | undefined = next.done ? undefined : next.value
  const failed = chunk?.type === 'finish' && chunk.reason.kind === 'error'
  const kind = failed ? 1 : 2
  return { kind: next.done ? 0 : kind, chunk }
}

function errorFailure(chunk: StreamChunk): ModelFailure {
  return (chunk as { reason: { failure: ModelFailure } }).reason.failure
}

function emptyAttempt(): AttemptResult {
  return { kind: 'retryable', failure: leafPolicy<ModelFailure>('retryEmpty', null) }
}

function hold(chunk: StreamChunk, blocks: Set<number>, size: number, cap: number): boolean {
  const facts = prefixFacts(chunk, blocks)
  return leafPolicy<boolean>('retryPrefix', [facts, size, cap])
}

function prefixFacts(chunk: StreamChunk, blocks: Set<number>) {
  if (chunk.type === 'reasoning-delta') return 'Delta'
  if (chunk.type === 'block-start' && chunk.blockType === 'reasoning') {
    blocks.add(chunk.index)
    return 'Start'
  }
  if (chunk.type !== 'block-end') return 'Other'
  const reasoning = chunk.block.type === 'reasoning'
  return { End: { reasoning, tracked: !reasoning && blocks.has(chunk.index) } }
}

/** Re-attach already-read chunks to the front of their iterator. */
async function* resume(
  held: readonly StreamChunk[],
  first: StreamChunk | undefined,
  iterator: AsyncIterator<StreamChunk>,
  teardownTimeoutMs: number,
): AsyncGenerator<StreamChunk> {
  let exhausted = false
  try {
    for (const chunk of held) yield chunk
    if (first !== undefined) yield first
    while (true) {
      const next = await iterator.next()
      if (next.done === true) {
        exhausted = true
        return
      }
      yield next.value
    }
  } finally {
    if (!exhausted) await closeIterator(iterator, teardownTimeoutMs)
  }
}

async function closeIterator(iterator: AsyncIterator<StreamChunk>, timeoutMs: number): Promise<void> {
  const closing = iterator.return?.()
  if (closing === undefined) return
  const settled = await waitForSettlement(
    Promise.resolve(closing),
    positiveFinite(timeoutMs, 'withRetry teardownTimeoutMs'),
  )
  if (!settled) {
    throw new ModelError(
      `retry attempt teardown exceeded ${timeoutMs}ms`,
      MODEL_ERROR_CODES.TEARDOWN_TIMEOUT,
    )
  }
}

