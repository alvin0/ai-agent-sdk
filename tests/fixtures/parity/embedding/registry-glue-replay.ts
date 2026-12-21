import { EmbeddingRegistry } from '../../../../packages/core/src/composition/embedding/registry.ts'
import { RuntimeEmbedding } from '../../../../packages/core/src/composition/embedding/manager.ts'
import { AgentSdkError } from '../../../../packages/core/src/errors/agent-sdk-error.ts'
import { FakeEmbeddingAdapter } from '../../embedding/fake-adapter.ts'

export function recordEmbeddingRegistryGlue() {
  const registry = new EmbeddingRegistry()
  const adapter = new FakeEmbeddingAdapter()
  const updates: (readonly string[])[] = []
  const unsubscribe = registry.onAdaptersUpdated(() => updates.push(registry.listRoutes()))
  const registration = registry.registerEmbeddingAdapter(['fixture'], adapter)
  const manager = new RuntimeEmbedding({
    registry, operations: { assertActive() {}, execute() { throw new Error('No call expected') } },
    options: { maxCachedHandles: 1 },
  })
  const options = { provider: 'fixture', model: 'fixture-model' }
  const first = manager.model(options)
  const cached = manager.model(options) === first
  const retained = registry.resolve(options.provider, options.model).adapter === adapter
  registration.replace(['fixture', 'alias'])
  const invalidated = manager.model(options) !== first
  const size = manager.cachedHandleCount
  unsubscribe()
  manager.dispose()
  registration()
  let failure
  try { registration.replace(['alias']) }
  catch (error) { if (error instanceof AgentSdkError) failure = error.code; else throw error }
  return { updates, cached, retained, invalidated, size, failure, final: registry.listRoutes() }
}
