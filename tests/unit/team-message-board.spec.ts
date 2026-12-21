import { expect, it } from 'vitest'
import { defineMemoryStore, type MemoryBinding, type MemoryLoadResult } from '@alvin0/ai-agent-sdk-core/memory'
import { ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import { createManagedAgentTeam, defineAgent, type ManagedAgentTeam, type ManagedAgentTeamOptions } from '@alvin0/ai-agent-sdk-core/agent'
import { boardExample } from '../../samples/multi-agent-offline/board.ts'
import { CollaborationAdapter, answer, call, deferred, execute, managed, runTool } from './collaboration-support.ts'

const channels = [{ name: 'dev' }]
async function invoke(group: ManagedAgentTeam, member: string, name: string, args: unknown) {
  const tool = group.team.toolsFor(member).find(t => t.name === name)
  if (!tool) throw new Error('Missing tool ' + name)
  return await runTool(tool, args)
}

function journal() {
  const rows = new Map<string, MemoryLoadResult>()
  const revisions: (string | null)[] = []
  const binding: MemoryBinding = {
    bindingId: 'shared', scope: { kind: 'team', namespace: 'tenant' }, requirement: 'required',
    store: defineMemoryStore({
      id: 'offline',
      async load(key) { return rows.get(key) },
      async commit({ key, snapshot, expectedRevision }) {
        expect(Object.isFrozen(snapshot.items)).toBe(true)
        revisions.push(expectedRevision)
        if ((rows.get(key)?.revision ?? null) !== expectedRevision) throw new Error('conflict')
        const revision = String(revisions.length)
        rows.set(key, { snapshot, revision })
        return { revision }
      },
    }),
  }
  return { binding, rows, revisions }
}

it('delivers a model-issued quiet mention to a lean team without collaboration mode', async () => {
  expect(await boardExample()).toBe('/root/audit reported The cache hit rate rose from 60% to 91%.')
})

it('keeps board tools opt-in and task tools independent', async () => {
  const off = managed()
  expect(off.team.toolsFor('lead').some(t => t.name === 'post')).toBe(false)
  const group = managed(undefined, { messageBoard: { channels } })
  expect(group.collaboration!.toolsFor('lead').map(t => t.name)).toEqual(expect.arrayContaining([
    'task_list', 'task_create', 'task_update', 'list_channels', 'post', 'append', 'subscribe', 'read_post', 'list_posts',
  ]))
  await execute(group, 'lead', 'post', { channel: 'dev', text: 'visible', request_id: 'x' })
  expect(await execute(group, 'lead', 'list_posts', { channel: 'dev' }))
    .toMatchObject({ posts: [{ preview: 'visible' }] })
  await execute(group, 'lead', 'task_list', {})
  expect(() => managed(undefined, { messageBoard: { channels: [...channels, ...channels] } })).toThrow()
})

it('queues bounded previews without waking a worker and suppresses replay, silent append and explicit opt-out', async () => {
  const adapter = new CollaborationAdapter()
  const group = managed(adapter, { messageBoard: { channels } })
  await group.spawn({ name: 'audit', task: 'Review.' })
  await group.awaitWorker('audit')
  const before = adapter.requests.length
  const notices = () => group.team.messages().filter(m => JSON.stringify(m.content).includes('Use read_post'))
  await invoke(group, 'audit', 'subscribe', { channel: 'dev', subscribed: true, request_id: 's' })
  const root = { channel: 'dev', request_id: 'x', text: 'x'.repeat(500) + 'private-tail', mentions: ['/root/audit'] }
  const first = await invoke(group, 'lead', 'post', root)
  expect(first).toMatchObject({ post_id: 'p1', thread_id: 'p1', author: '/root' })
  expect(await invoke(group, 'lead', 'post', root)).toEqual(first)
  expect(notices()).toHaveLength(1)
  expect(notices()[0]).toMatchObject({ delivery: 'quiet', target: 'audit', sender: 'lead' })
  expect(JSON.stringify(notices())).not.toContain('private-tail')
  await expect(invoke(group, 'lead', 'append', root)).rejects.toThrow(/request_id/)
  await invoke(group, 'lead', 'append', { ...root, request_id: 'a' })
  const reply = { channel: 'dev', thread_id: 'p1', request_id: 'x', text: 'ack' }
  await invoke(group, 'audit', 'post', reply)
  expect(notices()).toHaveLength(2)
  await invoke(group, 'lead', 'post', { ...reply, request_id: 'b' })
  expect(notices()).toHaveLength(3)
  await invoke(group, 'audit', 'subscribe', { channel: 'dev', thread_id: 'p1', subscribed: false, request_id: 't' })
  await invoke(group, 'lead', 'post', { ...reply, request_id: 'c', mentions: ['/root/audit'] })
  expect(notices()).toHaveLength(3)
  expect(adapter.requests).toHaveLength(before)
  expect(await invoke(group, 'audit', 'list_posts', { channel: 'dev', thread_id: 'p1', limit: 1 }))
    .toMatchObject({ posts: [{ post_id: 'p3', author: '/root/audit' }], next_offset: 1 })
})

it('checks permissions on every operation including guessed ids and mentions', async () => {
  const group = managed(undefined, { messageBoard: { channels: [
    { name: 'dev', read: ['/root'] }, { name: 'shared', post: ['/root'], reply: ['/root/audit'] },
  ] } })
  await group.spawn({ name: 'audit', task: 'Review.' })
  await group.awaitWorker('audit')
  const body = { channel: 'dev', text: 'PRIVATE~board/restricted-payload', request_id: 'r', mentions: ['/root/audit'] }
  await invoke(group, 'lead', 'post', body)
  expect(JSON.stringify(group.team.messages())).not.toContain('PRIVATE~board/restricted-payload')
  await expect(invoke(group, 'audit', 'read_post', { post_id: 'p1' })).rejects.toThrow()
  await expect(invoke(group, 'audit', 'list_posts', { channel: 'dev' })).rejects.toThrow()
  await expect(invoke(group, 'audit', 'subscribe', { channel: 'dev', subscribed: true, request_id: 'r' })).rejects.toThrow()
  expect(await invoke(group, 'audit', 'list_channels', {})).toEqual({ channels: [{ channel: 'shared', post: false, reply: true }] })
  const shared = { channel: 'shared', text: 'public', request_id: 's' }
  await expect(invoke(group, 'audit', 'post', shared)).rejects.toThrow()
  await invoke(group, 'lead', 'post', shared)
  await expect(invoke(group, 'audit', 'append', { ...shared, thread_id: 'p1' })).rejects.toThrow()
  expect(await invoke(group, 'audit', 'append', { ...shared, thread_id: 'p2' })).toMatchObject({ author: '/root/audit' })
  await expect(invoke(group, 'lead', 'post', { ...shared, request_id: 'reply', thread_id: 'p2' })).rejects.toThrow()
})

it('bounds text by UTF-8 bytes and returns complete escaped pages', async () => {
  const group = managed(undefined, { messageBoard: { channels } })
  const text = '🍪"\n'.repeat(10000)
  const body = { channel: 'dev', text, request_id: 'full' }
  await expect(invoke(group, 'lead', 'post', { ...body, text: '🍪'.repeat(16385) })).rejects.toThrow()
  await expect(invoke(group, 'lead', 'post', { ...body, mentions: Array(9).fill('/root') })).rejects.toThrow()
  await invoke(group, 'lead', 'post', body)
  await expect(invoke(group, 'lead', 'read_post', { post_id: 'p1', limit: 20001 })).rejects.toThrow()
  let offset: number | null = 0
  let result = ''
  do {
    const page = await invoke(group, 'lead', 'read_post', { post_id: 'p1', offset }) as {
      text: string; next_offset: number | null
    }
    expect(new TextEncoder().encode(JSON.stringify(page)).length).toBeLessThanOrEqual(12288)
    result += page.text
    offset = page.next_offset
  } while (offset !== null)
  expect(result).toBe(text)
})

it('separates the memory and board journals and persists subscriptions and deduplication across reloads', async () => {
  const { binding, rows, revisions } = journal()
  const options = { team: { id: 'stable' }, memory: { binding }, messageBoard: { channels, binding } }
  const first = managed(undefined, options)
  const body = { channel: 'dev', text: 'accepted', request_id: 'x' }
  await invoke(first, 'lead', 'post', body)
  await invoke(first, 'lead', 'memory_note', { kind: 'fact', text: 'different' })
  expect(rows.size).toBe(2)
  const second = managed(undefined, options)
  expect(await invoke(second, 'lead', 'post', body)).toMatchObject({ post_id: 'p1' })
  expect(revisions).toEqual([null, null])
  await second.spawn({ name: 'worker', task: 'Answer.' })
  await second.awaitWorker('worker')
  await invoke(second, 'worker', 'post', { ...body, thread_id: 'p1', text: 'reply' })
  expect(revisions).toEqual([null, null, '1'])
  expect(JSON.stringify(second.team.messages())).toContain('Use read_post')
  await expect(invoke(first, 'lead', 'post', { ...body, request_id: 'stale' })).rejects.toThrow()
  expect(revisions).toEqual([null, null, '1', '1'])
  expect(rows.size).toBe(2)
})

it('parks a model write until a successful CAS and resumes the original tool', async () => {
  const { binding, revisions } = journal()
  const adapter = new CollaborationAdapter((_, round) => round === 1
    ? call('post', { channel: 'dev', request_id: 'r', text: 'model write' }) : answer('ok'))
  const group = managed(adapter, { messageBoard: { channels, binding } })
  await group.run('Post a finding.')
  expect(revisions).toEqual([null])
  expect(JSON.stringify(adapter.requests[1]?.options.messages)).toContain('post_id')
  expect(await invoke(group, 'lead', 'read_post', { post_id: 'p1' })).toMatchObject({ author: '/root', text: 'model write' })
})

it('commits simultaneous member memory writes in admission order without losing an author', async () => {
  const { binding, revisions } = journal()
  const release = deferred(), entered = deferred()
  const store = defineMemoryStore({
    id: 'delay',
    load: (key, options) => binding.store.load(key, options),
    async commit(input, options) {
      if (input.expectedRevision === null) { entered.resolve(); await release.promise }
      return binding.store.commit(input, options)
    },
  })
  const group = managed(undefined, { memory: { binding: { ...binding, store } } })
  for (const name of ['alpha', 'beta']) {
    await group.spawn({ name, task: 'Review.' })
    await group.awaitWorker(name)
  }
  const first = invoke(group, 'alpha', 'memory_note', { kind: 'fact', text: 'one' })
  await entered.promise
  const second = invoke(group, 'beta', 'memory_note', { kind: 'fact', text: 'two' })
  release.resolve()
  await Promise.all([first, second])
  expect(revisions).toEqual([null, '1'])
  await group.consolidateMemory(entries => {
    expect(entries.map(e => [e.author, e.id])).toEqual([['/root/alpha', 'note:1'], ['/root/beta', 'note:2']])
    return { kind: 'decision', text: 'verified' }
  })
})

it('never probes the absent store options again on member runs', async () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], new CollaborationAdapter())
  const probes: string[] = []
  const options: ManagedAgentTeamOptions = {
    registry,
    lead: defineAgent({ id: 'lead', provider: 'test', model: 'gpt-6-luna', mode: 'basic', instructions: 'Review.' }),
  }
  const record = (op: string, key: PropertyKey) => {
    if (key === 'memory' || key === 'messageBoard') probes.push(op + key)
  }
  const group = createManagedAgentTeam(new Proxy(options, {
    get(target, key, receiver) { record('read ', key); return Reflect.get(target, key, receiver) },
    has(target, key) { record('has ', key); return Reflect.has(target, key) },
  }))
  try {
    expect(probes.filter(p => p.startsWith('read'))).toEqual([])
    probes.length = 0
    await group.run('first')
    await group.spawn({ name: 'audit', task: 'Check.' })
    await group.awaitWorker('audit')
    await group.run('second')
    expect(probes).toEqual([])
  } finally { await group.dispose(); await group.team.dispose() }
})

it('does not announce a rejected write or reuse a closed member capability', async () => {
  const { binding } = journal()
  const group = managed(undefined, { messageBoard: { channels, binding: { ...binding,
    store: defineMemoryStore({ id: 'rejected', async load() { return undefined },
      async commit() { throw new Error('conflict') } }),
  } } })
  await group.spawn({ name: 'audit', task: 'Review.' })
  await group.awaitWorker('audit')
  const stale = group.team.toolsFor('audit').find(t => t.name === 'list_channels')!
  await group.closeWorker('audit')
  await expect(Promise.resolve().then(() => runTool(stale, {}))).rejects.toThrow()
  await group.spawn({ name: 'other', task: 'Confirm.' })
  await group.awaitWorker('other')
  await expect(invoke(group, 'lead', 'post', {
    channel: 'dev', request_id: 'r', mentions: ['/root/other'], text: 'proposed',
  })).rejects.toThrow()
  expect(JSON.stringify(group.team.messages())).not.toContain('Use read_post')
})
