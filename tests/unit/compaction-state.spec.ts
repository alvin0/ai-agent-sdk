import { describe, expect, it } from 'vitest'
import { ContextCompactor, History, resolveCompactionConfig } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter, ModelRegistry, createMessage, createTextMessage } from '@alvin0/ai-agent-sdk-core'
import type { StreamChunk } from '@alvin0/ai-agent-sdk-core'

class ScriptedCompactionAdapter extends ModelAdapter {
  private round = 0

  constructor(private readonly rounds: readonly (readonly StreamChunk[])[]) { super() }

  async * stream(): AsyncIterable<StreamChunk> {
    yield* this.rounds[this.round++] ?? []
  }
}

function deferred() {
  let release = () => {}
  const pending = new Promise<void>(resolve => { release = resolve })
  return { pending, release }
}

function textRound(text: string): StreamChunk[] {
  return [
    { type: 'text-delta', index: 0, text },
    { type: 'block-end', index: 0, block: { type: 'text', text } },
    { type: 'finish', reason: { kind: 'stop' } },
  ]
}

function overflowRound(): StreamChunk[] {
  return [{
    type: 'finish',
    reason: {
      kind: 'error',
      failure: { code: 'CONTEXT_WINDOW_EXCEEDED', message: 'synthetic summary overflow' },
    },
  }]
}

type HookContext = Parameters<ContextCompactor['onRequestError']>[0]
  & Parameters<ContextCompactor['beforeStep']>[0]

function compactionHooks(rounds: readonly (readonly StreamChunk[])[] = [], onPrepare?: () => void) {
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Synthetic objective '.repeat(80)) })
  history.append({ kind: 'assistant', message: createMessage({
    role: 'assistant',
    source: { kind: 'model', provider: 'test', model: 'scripted' },
    content: [{ type: 'text', text: 'Synthetic progress '.repeat(80) }],
  }) })
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new ScriptedCompactionAdapter(rounds))
  const attempted: number[] = []
  const compactor = new ContextCompactor({
    registry,
    config: () => ({ provider: 'test', model: 'scripted' }),
    history: () => {
      attempted.push(history.generation())
      onPrepare?.()
      return history
    },
    system: () => '',
    tools: () => [],
    policy: resolveCompactionConfig({
      auto: true, maxInputTokens: 100, retainTokens: 10, maxSummaryTokens: 512,
      compactionRetries: 0, maxOverflowRetries: 1, teardownTimeoutMs: 1_000,
    }),
  })
  function context(turn: number, overrides: Partial<HookContext> = {}): HookContext {
    return {
      turn, step: 1, consecutiveFailures: 1, retries: 0, messages: [],
      failure: { code: 'CONTEXT_WINDOW_EXCEEDED', message: 'synthetic overflow' },
      snapshot: history.snapshot(), signal: new AbortController().signal, emit: async () => undefined,
      ...overrides,
    }
  }
  return { history, compactor, context, attempted }
}

describe('compaction hook state', () => {
  const summary = '## Primary Request and Intent\n- Synthetic goal.\n## Next Step\n- Continue.'

  it('skips two eligible pressure hooks after failure without consuming cooldown on an abort', async () => {
    const { compactor, context, attempted } = compactionHooks([textRound(summary)], () => {
      if (attempted.length === 1) throw new Error('synthetic history failure')
    })
    let turnReads = 0
    const next = Object.defineProperty(context(3), 'turn', {
      get() { turnReads++; return 3 },
    })
    await compactor.beforeStep(context(1))
    await compactor.beforeStep(context(1, { signal: AbortSignal.abort() }))
    await compactor.beforeStep(context(2))
    await compactor.beforeStep(next)
    expect(attempted).toEqual([0])
    expect(turnReads).toBe(0)
    await compactor.beforeStep(next)
    expect(attempted).toEqual([0, 0])
    expect(turnReads).toBe(2)
  })

  it('applies a late overflow completion to the turn most recently selected by overlapping hooks', async () => {
    const { compactor, context, attempted } = compactionHooks([textRound(summary)])
    const started = deferred()
    const resume = deferred()
    const emit: HookContext['emit'] = async event => {
      if (event.type !== 'compaction-start') return
      started.release()
      await resume.pending
    }
    const first = compactor.onRequestError(context(1, { emit }))
    await started.pending
    const overlapping = await compactor.onRequestError(context(2))
    const overlappingPressure = await compactor.beforeStep(context(2))
    resume.release()
    expect(overlapping).toBeUndefined()
    expect(overlappingPressure).toBeUndefined()
    await expect(first).resolves.toBe('retry')
    await expect(compactor.onRequestError(context(2))).resolves.toBeUndefined()
    expect(attempted).toEqual([0])
    await expect(compactor.onRequestError(context(3))).resolves.toBeUndefined()
    expect(attempted).toEqual([0, 1])
  })

  it('keeps the overflow retry available after failure or an abort while completing', async () => {
    const { compactor, context, attempted, history } = compactionHooks([
      overflowRound(), textRound(summary),
    ])
    await expect(compactor.onRequestError(context(1))).resolves.toBeUndefined()
    const controller = new AbortController()
    const emit: HookContext['emit'] = async event => {
      if (event.type === 'compaction-end') controller.abort()
    }
    const aborted = compactor.onRequestError(context(1, { signal: controller.signal, emit }))
    await expect(aborted).resolves.toBeUndefined()
    expect(history.generation()).toBe(1)
    await expect(compactor.onRequestError(context(1))).resolves.toBeUndefined()
    expect(attempted).toEqual([0, 0, 1])
  })
})
