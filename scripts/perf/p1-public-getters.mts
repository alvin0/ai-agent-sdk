import assert from 'node:assert/strict'
import type * as Core from '@alvin0/ai-agent-sdk-core'
import type * as Agent from '@alvin0/ai-agent-sdk-core/agent'

type SDK = { core: typeof Core; agent: typeof Agent }

/** Exercise the public constructor, three concurrent worker admissions,
 * settlement, lead synthesis and both disposal surfaces. */
export async function teamGetters({ core, agent }: SDK, factory: boolean, nested = false) {
  const reads: string[] = []
  const lead = agent.defineAgent({
    id: 'lead', provider: 'benchmark', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Summarize the audit findings.', compaction: false,
  })
  const registry = new core.ModelRegistry()
  registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
    override async *stream(options: Core.GenerateOptions): AsyncIterable<Core.StreamChunk> {
      const worker = /You are managed worker '([^']+)'/.exec(options.system ?? '')?.[1]
      const text = worker ? worker + ' verified its audit slice.' : 'Audit complete.'
      yield { type: 'text-delta', index: 0, text }
      yield { type: 'block-end', index: 0, block: { type: 'text', text } }
      yield { type: 'usage', usage: { inputTokens: 120, outputTokens: 30, totalTokens: 150 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const options: Agent.ManagedAgentTeamOptions = {
    registry, lead, closeTimeoutMs: 1234, maxQueued: 8, spawnTimeoutMs: 5432,
    depth: 0, maxDepth: 2, delegationMode: 'explicit', maxWorkers: 3, collaboration: false,
    ...(factory ? { workerSessionOptionsFactory: () => ({ compaction: false as const }) } : {}),
    ...(nested ? {
      leadSessionOptions: { get compaction() { reads.push('lead.compaction'); return false as const } },
      workerSessionOptions: { get compaction() { reads.push('worker.compaction'); return false as const } },
    } : {}),
  }
  const team = agent.createManagedAgentTeam(new Proxy(options, {
    get(target, key, receiver) {
      reads.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  }))
  try {
    const workers = await Promise.all([0, 1, 2].map(index =>
      team.spawn({ name: 'audit_' + index, task: 'Audit slice ' + index + '.', context: 'fresh' })))
    const reports = await Promise.all(workers.map(worker => team.awaitWorker(worker.name)))
    assert(reports.every(report => report?.succeeded))
    assert.equal((await team.run('Summarize the reports.')).text, 'Audit complete.')
  } finally {
    await team.dispose()
    await team.team.dispose()
  }
  return reads
}

/** Get-only audit for additional entry points. Keep order differences visible
 * even when the number of reads is identical. */
export async function publicGetters(
  { core, agent }: SDK,
  embedding: typeof import('@alvin0/ai-agent-sdk-core/embedding'),
  provider: typeof import('@alvin0/ai-agent-sdk-core/provider'),
) {
  const trace: Record<string, string[]> = {}
  function watch<T extends object>(key: string, obj: T): T {
    const reads = trace[key] = [] as string[]
    return new Proxy(obj, {
      get(target, key, receiver) {
        reads.push(String(key))
        return Reflect.get(target, key, receiver)
      },
    })
  }
  const registry = new core.ModelRegistry()
  const tool = agent.defineTool(watch('defineTool', {
    name: 'read', description: 'Read', parameters: { type: 'object' }, execute() { return {} },
  }))
  const program = agent.defineTool({ name: 'program', description: 'Run', parameters: {}, execute() { return {} } })
  const lead = agent.defineAgent(watch('defineAgent', {
    id: 'lead', instructions: 'Check', provider: 'benchmark', model: 'gpt-6-luna',
    mode: 'basic' as const, tools: [tool, program],
  }))
  const session = lead.createSession(watch('createSession', {
    registry, compaction: false as const,
    experimentalPrograms: [watch('program', { tool: 'program', allow: ['read'], maxCalls: 4, exposure: 'code-only' as const })],
  }))
  await session.close()
  const team = new agent.AgentTeam(watch('AgentTeam', { id: 'example', maxMembers: 8 }))
  await team.dispose()
  class Offline extends embedding.EmbeddingAdapter {
    override async embedBatch(batch: Parameters<InstanceType<typeof embedding.EmbeddingAdapter>['embedBatch']>[0]) {
      return { vectors: batch.items.map(item => ({ index: item.index, values: [1, 0] })) }
    }
  }
  const runtime = await core.createAgentRuntime(watch('createAgentRuntime', {
    providers: [provider.defineEmbeddingProviderPlugin({
      id: 'offline-embeddings', displayName: 'Offline embeddings', routes: ['offline'],
      setup(registrar) { registrar.registerEmbeddingAdapter(new Offline()) },
    })],
  }))
  try {
    const model = runtime.embeddingModel(watch('embeddingModel', { provider: 'offline', model: 'offline-embedding', dimensions: 2 }))
    await model.embedMany(watch('embedMany', { values: ['a', 'b'], purpose: 'retrieval-document' as const }))
  } finally { await runtime.close() }
  return trace
}

/** Duplicate admission happens after each complete role capture and before
 * team construction. Exercise the spread plus repeated context/tool reads. */
export function roleGetters({ core, agent }: SDK) {
  const reads: string[] = []
  const role = {
    get name() { reads.push('name'); return 'audit' },
    get description() { reads.push('description'); return 'Review a slice' },
    get context() { reads.push('context'); return 'fresh' as const },
    get tools() { reads.push('tools'); return ['read'] },
  }
  const lead = agent.defineAgent({
    id: 'lead', provider: 'benchmark', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Review the audit.', compaction: false,
  })
  const registry = new core.ModelRegistry()
  assert.throws(() => agent.createManagedAgentTeam({
    lead, registry, get roles() { reads.push('roles'); return [role, role] },
  }), { message: 'managed agent roles contain a duplicate name' })
  return reads
}
