import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { ManagedSettlements } from '../../packages/core/src/agent/team/managed-settlements.ts'
import { spawnManagedBatch } from '../../packages/core/src/agent/team/managed-batch-spawn.ts'
import { TeamResults } from '../../packages/core/src/agent/team/team-results.ts'
import type { AgentTeamMember } from '../../packages/core/src/agent/team/types.ts'
import { GatedTeam, create, tool } from './team-push-join.fixture.ts'

function parity<T>(name: string, actual: T): void {
  const file = new URL(`../fixtures/parity/team/${name}.json`, import.meta.url)
  expect(actual).toEqual(JSON.parse(readFileSync(file, 'utf8')))
}

it('replays seeded push settlement orders through the public managed team', async () => {
  let seed = 0x19283
  const schedules = []
  for (let run = 0; run < 12; run++) {
    const roster = ['a', 'b', 'c']
    const order = [...roster]
    for (let end = order.length - 1; end > 0; end--) {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
      const index = seed % (end + 1)
      ;[order[index], order[end]] = [order[end]!, order[index]!]
    }
    const adapter = new GatedTeam(roster)
    const team = create(adapter)
    const notices: string[] = []
    const running = team.run('Research')
    await vi.waitFor(() => expect(team.lead.lastOutcome()?.yielded).toBe(true))
    for (const name of order) {
      adapter.gates.get(name)!.resolve()
      await team.awaitWorker(name)
      await team.team.whenIdle('lead')
    }
    const response = await running
    for (const message of team.lead.history.messages()) {
      if (message.source.kind !== 'app' || message.source.producer !== 'managed-team-settlement') continue
      for (const block of message.content) {
        if (block.type !== 'text') continue
        const payload = block.text.split('\n')[1]
        if (payload) notices.push(...(JSON.parse(payload) as { worker: string }[]).map(result => result.worker))
      }
    }
    schedules.push({ seed, order, notices, text: response.text, yielded: response.outcome.yielded === true,
      remaining: (await tool(team, 'wait_agents', { targets: roster })).results })
    await team.dispose()
  }
  parity('push', schedules)
}, 15_000)

it('replays cancelled collectors and bounded archives across close churn', () => {
  const results = new TeamResults()
  const member = (name: string, text: string): AgentTeamMember => ({
    name, agentId: name, kind: 'local', role: 'peer', deliveries: [], status: 'idle', outcome: { kind: 'completed', text },
  })
  const original = member('a', 'original')
  const followup = member('a', 'followup')
  const capture = results.capture('lead', [], ['a'])
  results.publish([original])
  results.publish([followup])
  capture.close()
  capture.release()
  const released = [...results.takeReleased('lead', ['a'])]
  const next = results.take('lead', [followup])
  for (let index = 0; index < 260; index++) results.archive(member(`w${index}`, String(index)))
  results.archive(member('w5', 'newest'))
  const retained = results.select([], ['w0', 'w3', 'w4', 'w5', 'w259']).map(value => [value.name, value.outcome])
  parity('claims', { released, next, retained, archiveCount: 260 })
})

it('captures batch admission at the worker and backlog boundaries', async () => {
  const records = []
  for (const [busy, queued, count] of [[0, 0, 4], [1, 1, 3], [2, 2, 1], [3, 0, 2]] as const) {
    const maxWorkers = 2
    const maxQueued = 2
    const requests = Array.from({ length: count }, (_, index) => ({ name: `w${index}`, task: 'work' }))
    const trace: string[] = []
    let error: string | undefined
    try {
      await spawnManagedBatch(requests, {
        reserved: names => { trace.push(`reserve:${names.join(',')}`) },
        started: () => {}, settled: () => {},
        queued: name => { trace.push(`queue:${name}`) },
      }, {
        busy, queued, maxWorkers, maxQueued,
        rejected: request => { trace.push(`reject:${request.name}`) },
        resolve: request => request as never,
        check: () => {},
        prepare: request => request,
        finish: () => {},
        warnings: () => [],
        start: async request => { trace.push(`start:${request.name}`); return { target: request.name, status: 'running' } },
        enqueue: () => {},
      })
    } catch (failure) {
      if (!(failure instanceof Error)) throw failure
      error = failure.message
    }
    records.push({ busy, queued, count, maxWorkers, maxQueued, trace, error: error ?? null })
  }
  parity('admission', records)
})

it('preserves the original thrown value when reading settlement wake facts', () => {
  const thrown = Symbol('caller failure')
  const settlements = new ManagedSettlements({
    team: { subscribe: () => () => {} },
    invocationSignal: () => { throw thrown },
    lead: () => { throw new Error('unexpected lead access') },
  } as never)
  let received: unknown
  try { settlements.wakeForReport({} as never) } catch (error) { received = error }
  expect(received).toBe(thrown)
  settlements.dispose()
})
