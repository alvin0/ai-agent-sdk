import { describe, expect, it, vi } from 'vitest'
import { ModelAdapter, ModelError, withFailover, withRetry } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, RetryAttempt, StreamChunk } from '@alvin0/ai-agent-sdk-core'

const request: GenerateOptions = { provider: 'group', model: 'test', messages: [] }
const answer = { type: 'text-delta', index: 0, text: 'answer' } satisfies StreamChunk
const progress = { type: 'usage-progress', usage: { inputTokens: 1 } } satisfies StreamChunk
const stop = { type: 'finish', reason: { kind: 'stop' } } satisfies StreamChunk
const failure = { message: 'try again', code: 'SERVER' }
const failed = { type: 'finish', reason: { kind: 'error', failure } } satisfies StreamChunk
const policy = {
  mode: 'normal' as const, maxRetries: 1, retryableCodes: ['SERVER', 'UNKNOWN'],
  backoff: { initialDelayMs: 1, maxDelayMs: 1, jitterRatio: 0 },
}

function makeAdapter(...streams: readonly (() => AsyncIterable<StreamChunk>)[]) {
  let dispatches = 0
  const adapter = new class extends ModelAdapter {
    override stream(): AsyncIterable<StreamChunk> {
      const selected = streams[Math.min(dispatches++, streams.length - 1)]!
      return selected()
    }
  }()
  return { adapter, count: () => dispatches }
}

function from(...chunks: readonly StreamChunk[]): () => AsyncIterable<StreamChunk> {
  return async function* () { yield* chunks }
}

async function drain(stream: AsyncIterable<StreamChunk>): Promise<StreamChunk[]> {
  const chunks: StreamChunk[] = []
  for await (const chunk of stream) chunks.push(chunk)
  return chunks
}

describe('retry stream commitment', () => {
  it('forwards provisional usage and retries an empty attempt', async () => {
    const source = makeAdapter(from(progress), from(answer, stop))
    const chunks = await drain(withRetry(source.adapter, { policy }).stream(request))
    expect(source.count()).toBe(2)
    expect(chunks).toEqual([progress, answer, stop])
    expect(chunks[0]).toBe(progress)
  })

  it('keeps provisional usage across members without committing the first member', async () => {
    const first = makeAdapter(from(progress, failed))
    const second = makeAdapter(from(answer, stop))
    const chunks = await drain(withFailover([
      { provider: 'first', adapter: first.adapter }, { provider: 'second', adapter: second.adapter },
    ]).stream(request))
    expect(first.count()).toBe(1)
    expect(second.count()).toBe(1)
    expect(chunks).toEqual([progress, answer, stop])
    expect(chunks[0]).toBe(progress)
  })

  it('tracks a reasoning block through its mismatched closing payload, including NaN indices', async () => {
    const start = { type: 'block-start', blockType: 'reasoning', index: NaN } satisfies StreamChunk
    const end = { type: 'block-end', index: NaN, block: { type: 'text', text: 'shape differs' } } satisfies StreamChunk
    const source = makeAdapter(from(start, end, progress, failed), from(answer, stop))
    const chunks = await drain(withRetry(source.adapter, {
      policy, bufferReasoningPrefix: true,
    }).stream(request))
    expect(source.count()).toBe(2)
    expect(chunks).toEqual([progress, answer, stop])
  })

  it('replays held chunks on drain in original object order after live progress', async () => {
    const start = { type: 'block-start', blockType: 'reasoning', index: 0 } satisfies StreamChunk
    const delta = { type: 'reasoning-delta', index: 0, text: 'thought' } satisfies StreamChunk
    const source = makeAdapter(from(start, progress, delta))
    const chunks = await drain(withRetry(source.adapter, {
      policy, bufferReasoningPrefix: true,
    }).stream(request))
    expect(source.count()).toBe(1)
    expect(chunks[0]).toBe(progress)
    expect(chunks[1]).toBe(start)
    expect(chunks[2]).toBe(delta)
  })

  it('commits at the reason cap and does not retry a later failure', async () => {
    const first = { type: 'reasoning-delta', index: 0, text: 'before cap' } satisfies StreamChunk
    const second = { type: 'reasoning-delta', index: 0, text: 'after cap' } satisfies StreamChunk
    const source = makeAdapter(from(first, second, failed), from(answer, stop))
    const chunks = await drain(withRetry(source.adapter, {
      policy, bufferReasoningPrefix: { maxChunks: 1 },
    }).stream(request))
    expect(source.count()).toBe(1)
    expect(chunks).toEqual([first, second, failed])
  })

  it('waits for source return when the consumer stops at progress inside a held prefix', async () => {
    const observations: string[] = []
    const held = async function* (): AsyncGenerator<StreamChunk> {
      try {
        yield { type: 'reasoning-delta', index: 0, text: 'discarded' }
        yield progress
        observations.push('pulled after stop')
        yield answer
      } finally {
        observations.push('return')
        await Promise.resolve()
        observations.push('returned')
      }
    }
    const source = makeAdapter(held, from(stop))
    const iterator = withRetry(source.adapter, { policy, bufferReasoningPrefix: true })
      .stream(request)[Symbol.asyncIterator]()
    expect((await iterator.next()).value).toBe(progress)
    await iterator.return?.()
    expect(observations).toEqual(['return', 'returned'])
    expect(source.count()).toBe(1)
  })

  it('classifies at the cap before committing and waits for iterator return before retrying', async () => {
    const observations: string[] = []
    let reads = 0
    const candidate = {
      get type(): 'reasoning-delta' {
        observations.push('type')
        if (++reads === 3) throw new ModelError('cap getter failed', 'SERVER')
        return 'reasoning-delta'
      },
      index: 0, text: 'never commit',
    } satisfies StreamChunk
    const bad = (): AsyncIterable<StreamChunk> => (async function* () {
      try {
        yield { type: 'reasoning-delta', index: 0, text: 'held' }
        yield candidate
      } finally {
        observations.push('return')
        await Promise.resolve()
        observations.push('returned')
      }
    })()
    const source = makeAdapter(bad, from(answer, stop))
    const chunks = await drain(withRetry(source.adapter, {
      policy, bufferReasoningPrefix: { maxChunks: 1 },
      onRetry: attempt => { observations.push(`retry:${attempt.failure.code}`) },
    }).stream(request))
    expect(observations).toEqual(['type', 'type', 'type', 'return', 'returned', 'retry:SERVER'])
    expect(chunks).toEqual([answer, stop])
  })

  it('reads live error payload only after the first finish has closed its iterator', async () => {
    const observations: string[] = []
    const chunk = {
      type: 'finish',
      get reason() {
        observations.push('reason')
        return { kind: 'error', failure } as const
      },
    } satisfies StreamChunk
    const faulty = (): AsyncIterable<StreamChunk> => (async function* () {
      try { yield chunk } finally {
        observations.push('return')
        await Promise.resolve()
        observations.push('returned')
      }
    })()
    const source = makeAdapter(faulty, from(answer, stop))
    const onRetry = vi.fn<(attempt: RetryAttempt) => void>(() => { observations.push('retry') })
    await drain(withRetry(source.adapter, { policy, onRetry }).stream(request))
    expect(observations).toEqual(['reason', 'return', 'returned', 'reason', 'retry'])
    expect(onRetry.mock.calls[0]?.[0].failure).toBe(failure)
  })
})

