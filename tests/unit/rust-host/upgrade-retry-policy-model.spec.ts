import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { ModelAdapter, ModelError, withRetry, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'),
  'retry_policy.json')

function failure(mode: string) {
  if (mode === 'requested') return new ModelError('wait', 'RATE_LIMIT', { providerRetryAfterMs: 2 })
  if (mode === 'excess') return new ModelError('wait', 'RATE_LIMIT', { providerRetryAfterMs: 9 })
  if (['always', 'deny', 'allow'].includes(mode)) return new ModelError('key', 'AUTH')
  return new ModelError('retry', 'SERVER')
}

function attempt(mode: string, trace: unknown[]) {
  let count = 0
  return new class extends ModelAdapter {
    override async *stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
      trace.push({ sent: ++count, provider: input.provider })
      if (mode === 'empty' && count === 1) return
      if (mode.startsWith('thought')) {
        const text = 'step ' + count
        yield { type: 'block-start', index: 0, blockType: 'reasoning' }
        if (mode === 'thought-usage') yield { type: 'usage-progress', usage: { inputTokens: 2 } }
        yield { type: 'reasoning-delta', index: 0, text, kind: 'content' }
        yield { type: 'block-end', index: 0, block: { type: 'reasoning', text, kind: 'content' } }
        if (mode === 'thought-end') return
      }
      if (mode !== 'limit' && count > 2) {
        yield { type: 'finish', reason: { kind: 'stop' } }
        return
      }
      if (mode === 'visible') yield { type: 'block-start', index: 0, blockType: 'text' }
      if (mode === 'progress') yield { type: 'usage-progress', usage: { inputTokens: 1 } }
      throw failure(mode)
    }
  }()
}

function reasoning(mode: string) {
  if (mode === 'thought-cap') return { maxChunks: 2 }
  if (mode === 'thought-exact') return { maxChunks: 3 }
  return mode.startsWith('thought') && mode !== 'thought-live'
}

async function run(mode: string) {
  const trace: unknown[] = []
  const backoff = { initialDelayMs: 4, maxDelayMs: 8, jitterRatio: 0.5 }
  const adapter = withRetry(attempt(mode, trace), {
    bufferReasoningPrefix: reasoning(mode),
    policy: mode === 'always' ? { mode: 'always', backoff } : {
      mode: 'normal', maxRetries: 2, backoff, ...(mode === 'allow' ? { retryableCodes: ['AUTH'] } : {}),
    },
    random() { trace.push('random'); return 0.25 },
    onRetry({ attempt, provider, maxRetries, failure, delayMs }) {
      trace.push({ attempt, provider, maxRetries: maxRetries ?? null, code: failure.code, delayMs })
      if (mode === 'observer') throw new Error('metrics failed')
    },
  })
  try {
    const signal = new AbortController().signal
    for await (const chunk of adapter.stream({ provider: 'pool', model: 'm', messages: [], signal })) {
      if (chunk.type === 'finish' && chunk.reason.kind === 'error') trace.push({ error: chunk.reason.failure.code })
      else if (chunk.type === 'reasoning-delta') trace.push([chunk.type, chunk.text])
      else trace.push(chunk.type)
    }
  } catch (error) { trace.push({ error: (error as ModelError).code }) }
  return { mode, trace }
}

it('records admission, sample order, provider delays, callbacks, usage, limits and first output', async () => {
  const report = []
  for (const mode of [
    'limit', 'progress', 'visible', 'requested', 'excess', 'always', 'deny', 'allow', 'observer',
    'empty', 'thought-live', 'thought-cap', 'thought-exact', 'thought-usage', 'thought-end',
  ]) {
    report.push(await run(mode))
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
