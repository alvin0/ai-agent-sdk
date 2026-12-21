import { expect, it } from 'vitest'
import * as core from '@alvin0/ai-agent-sdk-core'
import * as agent from '@alvin0/ai-agent-sdk-core/agent'
import { teamGetters, roleGetters } from '../../../scripts/perf/p1-public-getters.mts'

it('captures an aliased role once and still rejects its duplicate name', () => {
  expect(roleGetters({ core, agent }).sort()).toEqual(['context', 'description', 'name', 'roles', 'tools'])
})

// The historical 65bdc1d trace is informational. Assert the full multiset
// of supplied fields across construction, three worker runs and disposal.
for (const factory of [false, true]) {
  for (const nested of [false, true]) {
    it(`captures managed options once (factory=${factory}, nested=${nested})`, async () => {
      const trace = await teamGetters({ core, agent }, factory, nested)
      const fields = [
        'registry', 'lead', 'closeTimeoutMs', 'maxQueued', 'spawnTimeoutMs',
        'depth', 'maxDepth', 'delegationMode', 'maxWorkers', 'collaboration',
      ]
      if (factory) fields.push('workerSessionOptionsFactory')
      if (nested) fields.push('leadSessionOptions', 'workerSessionOptions', 'lead.compaction', 'worker.compaction')
      expect(trace.sort()).toEqual(fields.sort())
    })
  }
}

it('keeps team ancestry live without enumerating unrelated options', async () => {
  const reads: string[] = []
  let depth = 1
  const team = new agent.AgentTeam({
    get id() { reads.push('id'); return 'observed' },
    get maxMembers() { reads.push('members'); return 8 },
    get depth() { reads.push('depth'); return depth },
    get parentTeamId() { reads.push('parent'); return 'parent' },
  })
  try {
    expect(reads).toEqual(['id', 'members'])
    depth = 2
    expect(team.snapshot()).toMatchObject({ depth, parentTeamId: 'parent' })
    expect(reads).toEqual(['id', 'members', 'depth', 'parent', 'parent'])
  } finally { await team.dispose() }
})

it('retains both captured factories, their receiver and their shared request', async () => {
  const lead = agent.defineAgent({
    id: 'lead', provider: 'offline', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Summarize.', compaction: false,
  })
  const registry = new core.ModelRegistry()
  registry.registerAdapter(['offline'], new class extends core.ModelAdapter {
    override async *stream(): AsyncIterable<core.StreamChunk> {
      yield { type: 'text-delta', index: 0, text: 'Done.' }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Done.' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const calls: [string, unknown, unknown][] = []
  let reads = 0
  const source: agent.ManagedAgentTeamOptions = {
    registry, lead,
    get workerFactory() {
      reads++
      return function (this: unknown, request: unknown) {
        calls.push(['worker', this, request])
        return lead
      }
    },
    get workerSessionOptionsFactory() {
      reads++
      return function (this: unknown, request: unknown) {
        calls.push(['options', this, request])
        return { compaction: false as const }
      }
    },
  }
  const team = agent.createManagedAgentTeam(source)
  try {
    expect(reads).toBe(2)
    expect(calls).toHaveLength(0)
    await team.spawn({ name: 'audit', task: 'Verify.', context: 'fresh' })
    expect((await team.awaitWorker('audit'))?.text).toBe('Done.')
    expect(reads).toBe(2)
    expect(calls.map(([call]) => call)).toEqual(['worker', 'options'])
    for (const [, receiver, request] of calls) {
      expect(receiver).toBe(source)
      expect(request).toBe(calls[0]?.[2])
      expect(request).toMatchObject({ name: 'audit' })
    }
  } finally {
    await team.dispose()
    await team.team.dispose()
  }
})
