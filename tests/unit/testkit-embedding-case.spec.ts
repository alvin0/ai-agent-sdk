import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import type { AgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { expect, it, vi } from 'vitest'
import {
  createCase, declaredConcurrency, declaredLimits, embeddingOptions, requiredSpace, withRuntime,
} from '../../packages/testkit/src/provider/embedding/case-support.ts'
import {
  EMBEDDING_CONFORMANCE_DEFAULTS, embeddingConformanceInputs,
} from '../../packages/testkit/src/provider/embedding/config.ts'
import type {
  EmbeddingConformanceCase, EmbeddingConformanceCaseInput, EmbeddingConformanceScenario,
} from '../../packages/testkit/src/provider/embedding/types.ts'
import cases from '../fixtures/parity/testkit/embedding-case.json'
import lifecycle from '../fixtures/parity/testkit/embedding-lifecycle.json'

vi.mock('@alvin0/ai-agent-sdk-core', async (load) => ({
  ...await load<typeof import('@alvin0/ai-agent-sdk-core')>(), createAgentRuntime: vi.fn(),
}))

type Result = { value?: unknown; error?: { name: string; message: string } }

function observe(run: () => unknown): Result {
  try {
    return { value: run() }
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { error: { name: error.name, message: error.message } }
  }
}

it('keeps the frozen corpus and the original UTF-16 label', () => {
  const label = 'fixture-\ud800'
  const corpus = embeddingConformanceInputs(1.25, label)
  expect(corpus).toEqual([
    `${EMBEDDING_CONFORMANCE_DEFAULTS.contentSentinel} ${label} document 0 body-0-payload payload 0`,
  ])
  expect(Object.isFrozen(corpus)).toBe(true)
  expect(() => embeddingConformanceInputs(Number.POSITIVE_INFINITY, label)).toThrow(RangeError)
})

it.each(cases.filter(row => row.operation === 'create'))('replays fixture admission for $variant', ({ variant, input, result }) => {
  if (!input) throw new Error('Missing TypeScript fixture input')
  let captured: EmbeddingConformanceCaseInput | undefined
  const actual = observe(() => {
    const candidate = createCase({
      create(request) {
        captured = request
        return (variant === 'null' ? null : {
          route: request.route,
          plugin: { id: variant === 'identity' ? 'wrong' : request.id, routes: [variant === 'route' ? 'wrong' : request.route] },
          model: variant === 'model' ? '' : 'fixture-embedding',
          dimensions: 3, concurrency: 2, batchLimits: { maxItems: 2, maxTokens: 128, maxBytes: 1024 },
          control: { snapshot: () => ({
            setupCalls: variant === 'setup' ? 1 : 0,
            cleanupCalls: variant === 'cleanup' ? 1 : 0,
            dispatches: variant === 'dispatch' ? [{}] : [],
          }) },
        }) as unknown as EmbeddingConformanceCase
      },
    }, input.scenario as EmbeddingConformanceScenario, input.inputs)
    return embeddingOptions(candidate, { dimensions: 4 })
  })
  expect(captured).toEqual(input)
  expect(actual).toEqual(result)
})

it.each(cases.filter(row => row.operation !== 'create'))('replays $operation admission for $value', ({ operation, value, inputCount, result }) => {
  const candidate = {
    batchLimits: value ?? undefined, concurrency: value ?? undefined, incompatibleSpace: value ?? undefined,
  } as unknown as EmbeddingConformanceCase
  const actual = observe(() => {
    switch (operation) {
      case 'limits': return declaredLimits(candidate, inputCount ?? 0)
      case 'concurrency': return declaredConcurrency(candidate)
      case 'space': return requiredSpace(candidate)
      default: throw new Error('Unexpected recording operation')
    }
  })
  expect(actual).toEqual(result)
})

it.each(lifecycle)('replays runtime cleanup for $variant', async ({ variant, trace, result }) => {
  const events: (string | number | undefined)[][] = []
  let setupCalls = 0
  let cleanupCalls = 0
  const taskError = new Error('task failed')
  const closeError = new Error('close failed')
  vi.mocked(createAgentRuntime).mockImplementationOnce(async (options) => {
    events.push(['start', options.startupTimeoutMs, options.closeTimeoutMs])
    if (variant === 'startup-error') throw new Error('startup failed')
    if (variant !== 'bad-setup') setupCalls += 1
    return { async close() {
      events.push(['close'])
      if (variant === 'close-error') throw closeError
      if (variant !== 'bad-cleanup') cleanupCalls = 1
    } } as unknown as AgentRuntime
  })
  const candidate = {
    plugin: {},
    control: { snapshot() {
      events.push(['snapshot', setupCalls, cleanupCalls])
      return { setupCalls, cleanupCalls, dispatches: [] }
    } },
  } as unknown as EmbeddingConformanceCase
  const done = withRuntime(candidate, { caseTimeoutMs: 31, startupTimeoutMs: 37, closeTimeoutMs: 41 }, async () => {
    events.push(['task'])
    if (variant === 'task-error' || variant === 'close-error') throw taskError
  })
  if ('error' in result && result.error) await expect(done).rejects.toMatchObject(result.error)
  else await expect(done).resolves.toBeUndefined()
  if (variant === 'task-error') await expect(done).rejects.toBe(taskError)
  if (variant === 'close-error') await expect(done).rejects.toBe(closeError)
  expect(events).toEqual(trace)
})
