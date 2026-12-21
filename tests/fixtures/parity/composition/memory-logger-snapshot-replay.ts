import { createRuntimeMemoryPersistence } from '../../../../packages/core/src/composition/memory/run.ts'
import { AgentMemory } from '../../../../packages/core/src/agent/memory/memory.ts'
import { AgentSdkError } from '../../../../packages/core/src/errors/agent-sdk-error.ts'
import { snapshotToolSources } from '../../../../packages/core/src/composition/tool-source/snapshot.ts'
import { createBusLogger } from '../../../../packages/core/src/observability/logger.ts'
import type { ObservationEvent } from '../../../../packages/core/src/observation/event.ts'
import type { SdkLogger } from '../../../../packages/core/src/logging/types.ts'

export async function recordMemoryLoggerSnapshot(): Promise<unknown> {
  const logs: unknown[] = []
  const logger: SdkLogger = {
    child() { return this },
    trace() {}, debug() {}, info(message) { logs.push(message) },
    warn() {}, error(message) { logs.push(message) }, fatal() {},
  }
  const signal = new AbortController().signal
  const storeCalls: unknown[] = []
  const store = {
    kind: 'memory-store' as const, apiVersion: 1 as const, id: 'fixture-store',
    async load(key: string) { storeCalls.push(['load', key, this === store]); return undefined },
    async commit(input: { key: string; expectedRevision: string | null }) {
      storeCalls.push(['commit', input.key, this === store, input.expectedRevision])
      return { revision: 'r2' }
    },
  }
  const persistence = createRuntimeMemoryPersistence({
    store, bindingId: 'fixture-memory', requirement: 'required',
    scope: { kind: 'fixed', key: 'fixture-key', sharedAcrossSessions: true },
  }, 'agent')
  const load = await persistence.load('conversation', signal, logger)
  const commit = await persistence.commit('conversation', { snapshot: new AgentMemory([]).snapshot(),
    expectedRevision: null }, signal, logger)

  const events: Pick<ObservationEvent, 'name' | 'sequence' | 'priority' | 'data'>[] = []
  const bus = createBusLogger({
    minimumLevel: 'info', resource: { sdkName: 'ai-agent-sdk', sdkVersion: 'test', runtime: 'unknown' },
    emit({ name, sequence, priority, data }) { events.push({ name, sequence, priority, data }) },
  }, { fields: { root: true } })
  bus.debug('filtered')
  bus.child({ child: true }).warn('child', { field: 1 })
  bus.info('parent')

  const source = {
    id: 'fixture-tools', kind: 'tool-source' as const, apiVersion: 1 as const,
    snapshot() {
      return { revision: this.id, tools: [
        { name: 'lookup', description: 'Lookup', parameters: { type: 'object' }, execute() { return null } },
      ] }
    },
  }
  const generations = snapshotToolSources([source], signal, logger)
  let conflict
  try { snapshotToolSources([source], signal, logger, ['lookup']) }
  catch (error) { if (error instanceof AgentSdkError) conflict = error.code; else throw error }
  return { memory: { load, commit, storeCalls }, events, snapshots: {
    references: generations.references, tools: generations.tools.map(tool => tool.name), conflict,
  } }
}
