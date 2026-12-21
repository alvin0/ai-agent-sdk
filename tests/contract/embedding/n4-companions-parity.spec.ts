import recording from '../../fixtures/parity/testkit/n4-embedding-checks.json' with { type: 'json' }
import { expect, it } from 'vitest'
import { EMBEDDING_CONFORMANCE_SCENARIOS, ProviderConformanceError, runEmbeddingConformanceSuite } from '@alvin0/ai-agent-sdk-testkit'
import type { EmbeddingConformanceFixture } from '@alvin0/ai-agent-sdk-testkit'
import { openAiEmbeddingConformanceFixture } from './provider-conformance-fixture.ts'

it('replays the embedding check order and assertion details', async () => {
  const original = openAiEmbeddingConformanceFixture()
  const scenarios: string[] = []
  let retryAttempts = 0
  const fixture: EmbeddingConformanceFixture = {
    create(input) {
      scenarios.push(input.scenario)
      const candidate = original.create(input)
      switch (input.scenario) {
        case 'embedding-abort-in-flight':
          return { ...candidate, batchLimits: { ...candidate.batchLimits, maxItems: 12 } }
        case 'embedding-retry-cost':
          return {
            ...candidate,
            expectedAttempts: 9,
            control: { ...candidate.control, snapshot() {
              const snapshot = candidate.control.snapshot()
              if (input.inputs[0]?.includes(' retry document ')) retryAttempts = snapshot.dispatches.length
              return snapshot
            } },
          }
        case 'embedding-cache-key':
          return { ...candidate, alternateDimensions: candidate.dimensions ?? 3 }
        case 'embedding-space-mismatch': {
          const { incompatibleSpace: _space, ...withoutSpace } = candidate
          return withoutSpace
        }
        case 'embedding-reordered-response':
          return { ...candidate, control: { ...candidate.control, providerVectors: () => new Map() } }
        case 'generation-only-plugin':
          return original.create({ ...input, scenario: 'embedding-only-runtime' })
        default: return candidate
      }
    },
  }
  const report = await runEmbeddingConformanceSuite(fixture).catch((error: unknown) => {
    if (error instanceof ProviderConformanceError) return error.report
    throw error
  })
  expect({ declaredScenarios: EMBEDDING_CONFORMANCE_SCENARIOS, scenarios, retryAttempts, report }).toEqual(recording)
})
