import type { GenerateOptions } from '../contract/generate-options.ts'
import { normalizeModelFailure, type ModelFailure } from '../errors/failure.ts'
import { ModelError } from '../errors/model-error.ts'
import type { StreamChunk } from '../stream/chunk.ts'
import type { WithRetryOptions } from './with-retry.ts'

import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { leafPolicy } from '../internal/rust-host/leaf.ts'

type Forward = { kind: 'forward'; chunks: AsyncIterable<StreamChunk> }
type AttemptResult = Forward | { kind: 'retryable'; failure: ModelFailure }
type RetryStep = { kind: 'finish'; chunk: StreamChunk } | { kind: 'wait'; ready: Promise<boolean> }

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
    failed: (failure: ModelFailure) => RetryStep,
  ): AsyncGenerator<StreamChunk, Forward | RetryStep> {
    const cap = reasoningBufferCap(this.options.bufferReasoningPrefix)
    let iterator: AsyncIterator<StreamChunk>
    try {
      iterator = dispatch(options)[Symbol.asyncIterator]()
    } catch (error: unknown) {
      return failed(normalizeModelFailure(error))
    }

    // Delegate only after the first successful read. An extra async generator
    // turn on failure lets a queued step-start listener run before onRetry.
    let first: IteratorResult<StreamChunk>
    try {
      first = await iterator.next()
      if (!first.done && first.value.type === 'usage-progress') {
        first = yield* this.readProgress(iterator, first.value)
      }
    } catch (error: unknown) {
      await this.close(iterator)
      return failed(normalizeModelFailure(error))
    }
    const { action, chunk } = opening(first, cap, false)
    if (action === 0) return failed(leafPolicy<ModelFailure>('retryEmpty', null))
    if (action === 1) {
      await this.close(iterator)
      return failed(errorFailure(chunk!))
    }
    const result = yield* this.readPrefix(iterator, { action, chunk }, cap)
    return result.kind === 'forward' ? result : failed(result.failure)
  }

  private async *readPrefix(
    iterator: AsyncIterator<StreamChunk>,
    first: ReturnType<typeof opening>,
    cap: number,
  ): AsyncGenerator<StreamChunk, AttemptResult> {
    const held: StreamChunk[] = []
    const blocks = new Set<number>()
    let { action, chunk } = first
    try {
      while (action === 3 && hold(chunk!, blocks, held.length, cap)) {
        held.push(chunk!)
        const next = yield* this.readProgress(iterator)
        const read = opening(next, cap, true)
        if (read.action === 1) {
          await this.close(iterator)
          return { kind: 'retryable', failure: errorFailure(read.chunk!) }
        }
        action = read.action
        chunk = read.chunk
      }
    } catch (error: unknown) {
      await this.close(iterator)
      return { kind: 'retryable', failure: normalizeModelFailure(error) }
    }
    return this.forward(held, chunk, iterator)
  }

  private async *readProgress(
    iterator: AsyncIterator<StreamChunk>,
    initial?: StreamChunk,
  ): AsyncGenerator<StreamChunk, IteratorResult<StreamChunk>> {
    let progress = initial
    while (true) {
      if (progress !== undefined) {
        let resumed = false
        try {
          yield progress
          resumed = true
        } finally {
          if (!resumed) await this.close(iterator)
        }
      }
      const next = await iterator.next()
      if (next.done || next.value.type !== 'usage-progress') return next
      progress = next.value
    }
  }

  private close(iterator: AsyncIterator<StreamChunk>): Promise<void> {
    return closeIterator(iterator, this.options.teardownTimeoutMs)
  }

  private forward(
    held: readonly StreamChunk[],
    chunk: StreamChunk | undefined,
    iterator: AsyncIterator<StreamChunk>,
  ): AttemptResult {
    return {
      kind: 'forward',
      chunks: resume(held, chunk, iterator, this.options.teardownTimeoutMs),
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

function opening(next: IteratorResult<StreamChunk>, cap: number, buffered: boolean) {
  const chunk: StreamChunk | undefined = next.done ? undefined : next.value
  const failed = chunk?.type === 'finish' && chunk.reason.kind === 'error'
  const kind = failed ? 1 : 2
  const action = requireRustRuntime().retryAttemptOpening(next.done ? 0 : kind, cap > 0, buffered)
  return { action, chunk }
}

function errorFailure(chunk: StreamChunk): ModelFailure {
  return (chunk as { reason: { failure: ModelFailure } }).reason.failure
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
  teardownTimeoutMs: number | undefined,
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

function closeIterator(iterator: AsyncIterator<StreamChunk>, timeoutMs: number | undefined): Promise<void> {
  const closing = iterator.return?.()
  if (closing === undefined) return Promise.resolve()
  const pending = Promise.resolve(closing)
  const delay = timeoutMs === undefined
    ? leafPolicy<number>('retryTeardown', null)
    : positiveFinite(timeoutMs, 'withRetry teardownTimeoutMs')
  return new Promise<void>((resolve, reject) => {
    const settled = (): void => {
      clearTimeout(timer)
      resolve()
    }
    const timer = setTimeout(() => {
      const failure = leafPolicy<ModelFailure>('retryTimeout', delay)
      reject(new ModelError(failure.message, failure.code))
    }, delay)
    pending.then(settled, settled)
  })
}
