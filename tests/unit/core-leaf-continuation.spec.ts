import { RuntimeResources } from '../../packages/core/src/platform/resources.ts'
import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { resolveBatchLimits, estimateTokens } from '../../packages/core/src/embedding/limits.ts'
import { defaultEmbeddingProfile, deriveSpaceId, isSpaceCompatible } from '../../packages/core/src/embedding/profile.ts'
import { unknownEmbeddingModel } from '../../packages/core/src/embedding/catalog.ts'
import { validateEmbeddingUsage, classifyEmbeddingUsageStatus } from '../../packages/core/src/embedding/usage.ts'
import { createObservability } from '../../packages/core/src/observability/bus.ts'
import { createBusLogger } from '../../packages/core/src/observability/logger.ts'
import { projectLog, projectMetrics, projectTrace } from '../../packages/core/src/observability/projections.ts'
import { TextAccumulator } from '../../packages/core/src/stream/text-accumulator.ts'
import { withIdleTimeout } from '../../packages/core/src/stream/idle-timeout.ts'
import type { CorrelationContext, ObservationEvent, ObservationResource } from '../../packages/core/src/observation/index.ts'

type Fixture = { operation: string; input: never; value: unknown }
type Replay = (input: never) => unknown | Promise<unknown>

function replay(file: string, operations: Record<string, Replay>) {
  const fixtures = JSON.parse(readFileSync(new URL(`../fixtures/parity/${file}.json`, import.meta.url), 'utf8')) as Fixture[]
  it.each(fixtures)(`${file} $operation %#`, async ({ operation, input, value }) => {
    expect(await operations[operation]!(input)).toEqual(value)
  })
}

type ProfileInput = { model: Parameters<typeof defaultEmbeddingProfile>[0]; options: Parameters<typeof defaultEmbeddingProfile>[1] }
type LimitsInput = { model: Parameters<typeof resolveBatchLimits>[0]; options?: Parameters<typeof resolveBatchLimits>[1] }

replay('embedding/profile-usage', {
  embeddingProfile: ({ model, options }: ProfileInput) => defaultEmbeddingProfile(model, options),
  embeddingLimits: ({ model, options }: LimitsInput) => {
    const { estimateTokens: _, ...limits } = resolveBatchLimits(model, options)
    return limits
  },
  unknownEmbeddingModel: (args: Parameters<typeof unknownEmbeddingModel>) => unknownEmbeddingModel(...args),
  embeddingSpace: deriveSpaceId,
  embeddingSpaces: (args: Parameters<typeof isSpaceCompatible>) => isSpaceCompatible(...args),
  embeddingUsage: validateEmbeddingUsage,
  embeddingUsageStatus: (args: Parameters<typeof classifyEmbeddingUsageStatus>) => classifyEmbeddingUsageStatus(...args),
  embeddingEstimateText: estimateTokens,
})

replay('observation/projections-shutdown', {
  projectTrace: (event: ObservationEvent) => projectTrace(event) ?? null,
  projectLog: (event: ObservationEvent) => projectLog(event) ?? null,
  projectMetrics,
  logger: ({ resource, correlation }: { resource: ObservationResource; correlation: CorrelationContext }) => {
    const events: ObservationEvent[] = []
    const logger = createBusLogger({ resource, minimumLevel: 'info', emit: event => events.push(event) }, {
      resource, correlation, fields: { outer: true },
      invocation: { scope: { monotonicMs: () => 12, nextSequence: () => 4 } },
    }).child({ child: true })
    logger.debug('suppressed')
    logger.warn('warning', { detail: 1 })
    return events.map(({ eventId: _, occurredAt: __, ...event }) => event)
  },
  shutdown: async ({ exporters, failure }: { exporters: string[]; failure: string }) => {
    const calls: string[] = []
    const bus = createObservability({ exporters: exporters.map(id => ({
      boundary: 'none' as const, requirement: 'best-effort' as const,
      exporter: {
        id,
        export: async ({ batchId }) => ({ batchId, accepted: true, retryable: false }),
        async shutdown() { calls.push(id); if (id === failure) throw new Error('failed') },
      },
    })) })
    return { calls, flush: await bus.shutdown() }
  },
})

replay('stream/continuation', {
  textAccumulator: ({ initial, parts }: { initial: string; parts: string[] }) => {
    const text = new TextAccumulator(initial)
    return parts.map(part => { text.append(part); return [text.text, text.length] })
  },
  streamWatchdog: async (mode: string) => {
    let reads = 0, closes = 0, error: string | null = null
    const chunks: string[] = []
    const source: AsyncIterable<string> = {
      [Symbol.asyncIterator]: () => ({
        next() {
          reads++
          if (mode !== 'completed') return new Promise(() => {})
          return Promise.resolve(reads === 1 ? { done: false, value: 'chunk' } : { done: true, value: undefined })
        },
        return() {
          closes++
          return mode === 'teardown' ? new Promise(() => {}) : Promise.resolve({ done: true, value: undefined })
        },
      }),
    }
    try { for await (const chunk of withIdleTimeout(source, 5, () => new Error('idle'), 5)) chunks.push(chunk) }
    catch (failure) { error = (failure as Error).message }
    return { reads, closes, chunks, error }
  },
})


it('matches timer and listener ownership across resource shutdown', () => {
  const expected = JSON.parse(readFileSync(new URL('../fixtures/parity/platform/resources.json', import.meta.url), 'utf8'))
  const resources = new RuntimeResources({
    monotonicNow: () => 0, wallNow: () => 0, randomHex: () => '0',
    controller: () => new AbortController(), after: () => () => {},
  })
  const controller = new AbortController()
  const scope = resources.cancellation([controller.signal], 10)
  const snapshot = () => [resources.isClosed, resources.pendingTimers, resources.pendingListeners, scope.signal.aborted]
  const snapshots = [snapshot()]
  scope.dispose()
  scope.dispose()
  snapshots.push(snapshot())
  const active = resources.cancellation([controller.signal], 10)
  resources.close()
  resources.close()
  snapshots.push(snapshot())
  expect({ snapshots, activeAborted: active.signal.aborted }).toEqual(expected)
})
