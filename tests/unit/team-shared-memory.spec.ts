import { expect, it } from 'vitest'
import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { createManagedAgentTeam, defineAgent, type ManagedAgentTeamOptions } from '@alvin0/ai-agent-sdk-core/agent'
import { defineMemoryStore, type MemoryBinding, type MemoryLoadResult } from '@alvin0/ai-agent-sdk-core/memory'
import { sharedMemoryExample } from '../../samples/multi-agent-offline/memory.ts'

type Options = ManagedAgentTeamOptions['memory']
type Call = [string, unknown]
function setup(memory?: Options, calls: Call[] = [], id = 'shared') {
  const requests: GenerateOptions[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
      requests.push(request)
      const command = calls.shift()
      if (command) {
        const [name, args] = command
        yield { type: 'block-end', index: 0, block: { type: 'tool-call',
          name, arguments: JSON.stringify(args), id: ToolCallId('call-' + requests.length) } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else {
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }
  }())
  const team = createManagedAgentTeam({
    registry, team: { id }, delegationMode: 'explicit',
    lead: defineAgent({ id: 'lead', provider: 'offline', model: 'gpt-6-luna', mode: 'basic',
      instructions: 'Audit the application.', compaction: false }),
    roles: [{ name: 'blind', description: 'Review independently.', memory: 'off' }],
    ...(memory ? { memory } : {}),
  })
  return { team, requests, async close() { await team.dispose(); await team.team.dispose() } }
}

function prompt(request?: GenerateOptions) {
  return request?.messages.filter(m => JSON.stringify(m).includes('"producer":"team-memory"'))
    .map(m => m.content.map(block => block.type === 'text' ? block.text : '').join('')).join('')
}

it('shares a worker finding through both model tools', async () => {
  expect(await sharedMemoryExample()).toBe('Latency fell to 40 ms.')
})

it('preserves default schemas, rejects unavailable forks and never exposes memory to an opted-out role', async () => {
  const off = setup()
  try {
    await off.team.run('Hello')
    expect(off.requests[0]?.tools?.some(t => t.name.startsWith('memory_'))).toBe(false)
    expect(prompt(off.requests[0])).toBe('')
    await expect(off.team.spawn({ task: 'audit', fork: 'memory' })).rejects.toThrow()
  } finally { await off.close() }
  const { team, requests, close } = setup({ seed: [{ kind: 'constraint', id: 'a', text: 'Hidden' }] })
  try {
    await expect(team.spawn({ task: 'audit', role: 'blind', fork: 'memory' })).rejects.toThrow()
    await expect(team.spawn({ task: 'audit', context: 'fork', fork: 'memory' })).rejects.toThrow()
    await team.spawn({ task: 'audit', name: 'one', role: 'blind' })
    await team.awaitWorker('one')
    expect(requests).toHaveLength(1)
    expect(prompt(requests[0])).toBe('')
    expect(requests[0]?.tools?.some(t => t.name.startsWith('memory_'))).toBe(false)
  } finally { await close() }
})

it('renders one fresh bounded projection per request and leaves lead history out of a memory fork', async () => {
  const { team, requests, close } = setup({ maxInjectedChars: 64,
    seed: [{ kind: 'progress', text: '🍪'.repeat(80) }] }, [
    ['memory_note', { kind: 'objective', id: 'target', text: 'Initial' }],
    ['memory_note', { kind: 'objective', id: 'target', text: 'Revised' }],
  ])
  try {
    await team.run('private lead history')
    expect(prompt(requests[1])).toContain('Initial')
    expect(prompt(requests[2])).toContain('Revised')
    await team.spawn({ task: 'child brief', name: 'one', fork: 'memory' })
    await team.awaitWorker('one')
    expect(JSON.stringify(requests.at(-1)?.messages)).not.toContain('private lead history')
    expect(prompt(requests.at(-1))).toContain('Revised')
    for (const request of requests) expect(prompt(request)!.length).toBeLessThanOrEqual(64)
    await team.consolidateMemory(rows => {
      expect(rows).toHaveLength(2)
      expect(rows[1]).toMatchObject({ author: '/root', pinned: true, id: 'target', text: 'Revised' })
      return { kind: 'decision', text: 'Verified', id: 'verified' }
    })
  } finally { await close() }
})

function journal() {
  const rows = new Map<string, MemoryLoadResult>()
  const commits: (string | null)[] = []
  const loads: string[] = []
  const binding: MemoryBinding = {
    bindingId: 'facts', scope: { kind: 'team', namespace: 'tenant' }, requirement: 'required',
    store: defineMemoryStore({
      id: 'offline',
      async load(key) { loads.push(key); return rows.get(key) },
      async commit({ key, snapshot, expectedRevision }) {
        expect(Object.isFrozen(snapshot)).toBe(true)
        commits.push(expectedRevision)
        if ((rows.get(key)?.revision ?? null) !== expectedRevision) throw new Error('conflict')
        const revision = String(commits.length)
        rows.set(key, { revision, snapshot })
        return { revision }
      },
    }),
  }
  return { rows, commits, loads, binding }
}

it('serializes concurrent CAS, restores authors and isolates team identities', async () => {
  const { binding, loads, commits } = journal()
  const a = setup({ binding })
  try {
    await Promise.all(['first', 'second'].map(text => a.team.consolidateMemory(() => ({ kind: 'fact', text }))))
    expect(commits).toEqual([null, '1'])
    expect(loads).toHaveLength(1)
  } finally { await a.close() }
  const b = setup({ binding }, [['memory_note', { kind: 'decision', text: 'third' }]])
  try {
    await b.team.run('read')
    expect(prompt(b.requests[0])).toContain('/root note:1')
    expect(prompt(b.requests[1])).toContain('third')
    expect(commits).toEqual([null, '1', '2'])
  } finally { await b.close() }
  const c = setup({ binding }, [], 'other')
  try {
    await c.team.run('read')
    expect(prompt(c.requests[0])).toBe('')
    expect(loads[2]).not.toBe(loads[1])
  } finally { await c.close() }
})

it('does not overwrite a concurrent writer or publish a rejected required update', async () => {
  const { binding, commits } = journal()
  const a = setup({ binding })
  const b = setup({ binding })
  try {
    await b.team.run('load first')
    await a.team.consolidateMemory(() => ({ kind: 'decision', text: 'accepted' }))
    await expect(b.team.consolidateMemory(() => ({ kind: 'decision', text: 'stale' }))).rejects.toThrow()
    expect(commits).toEqual([null, null])
  } finally { await a.close(); await b.close() }
})

it.each(['required', 'best-effort'] as const)('handles a failed %s load without issuing a create', async requirement => {
  let writes = 0
  const { binding } = journal()
  const { team, requests, close } = setup({ binding: { ...binding, requirement,
    store: defineMemoryStore({ id: 'failed', async load() { throw new Error('offline') },
      async commit() { writes++; return { revision: 'bad' } } }),
  } })
  try {
    const operation = team.consolidateMemory(() => ({ kind: 'decision', text: 'local' }))
    if (requirement === 'required') await expect(operation).rejects.toThrow()
    else {
      await operation
      await team.run('read')
      expect(prompt(requests[0])).toContain('local')
    }
    expect(writes).toBe(0)
  } finally { await close() }
})

it('admits a memory fork from the disclosed spawn_agent schema', async () => {
  const { team, requests, close } = setup({ seed: [{ id: 's', kind: 'fact', text: 'brief-only' }] }, [
    ['spawn_agent', { task: 'check rollout', name: 'sidecar', fork: 'memory' }],
  ])
  try {
    await team.run('delegate privately')
    const spawn = requests[0]?.tools?.find(t => t.name === 'spawn_agent')
    expect(JSON.stringify(spawn)).toContain('"memory"')
    const worker = requests.find(request => request.system?.includes("managed worker 'sidecar'"))
    expect(prompt(worker)).toContain('brief-only')
    expect(JSON.stringify(worker?.messages)).not.toContain('delegate privately')
  } finally { await close() }
})

it('keeps store cancellation distinct from an absent record', async () => {
  const { binding } = journal()
  const abort = new AbortController()
  let loads = 0
  const { team, close } = setup({ binding: { ...binding, store: defineMemoryStore({
    id: 'cancel', async load() {
      loads++
      if (loads === 1) abort.abort()
      return undefined
    },
    async commit() { return { revision: '1' } },
  }) } })
  try {
    await expect(team.consolidateMemory(() => ({ kind: 'progress', text: 'cancel' }), abort.signal)).rejects.toThrow()
    await team.consolidateMemory(rows => {
      expect(rows).toHaveLength(0)
      return { kind: 'progress', text: 'fresh' }
    })
    expect(loads).toBe(2)
  } finally { await close() }
})

it('keeps the previous remote revision on a best-effort commit failure and stops writing', async () => {
  const { binding } = journal()
  let attempts = 0
  const { team, close } = setup({ binding: { ...binding, requirement: 'best-effort', store: defineMemoryStore({
    id: 'failed-cas', async load() { return undefined },
    async commit() { attempts++; throw new Error('stale') },
  }) } })
  try {
    await team.consolidateMemory(() => ({ kind: 'fact', text: 'retained' }))
    await team.consolidateMemory(records => {
      expect(records[0]?.text).toBe('retained')
      return { kind: 'fact', text: 'local' }
    })
    expect(attempts).toBe(1)
  } finally { await close() }
})
