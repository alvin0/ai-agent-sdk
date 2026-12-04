import { describe, expect, it } from 'vitest'
import { TeamResults } from '../../packages/core/src/agent/team/team-results.ts'
import { getPersistentRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { AgentTeam } from '../../packages/core/src/agent/team/team.ts'
import { teamInternals } from '../../packages/core/src/agent/team/team-internal.ts'
import type { AgentTeamMember } from '../../packages/core/src/agent/team/types.ts'
import type { TeamSessionPort } from '../../packages/core/src/agent/team/contracts.ts'

function member(name: string, text = name): AgentTeamMember {
  return { name, agentId: name, kind: 'local', role: 'peer', status: 'idle', deliveries: ['quiet'],
    outcome: { kind: 'completed', text } }
}

function recipientCount(results: TeamResults): number {
  const claims = Reflect.get(results, 'claims') as object
  const names = getPersistentRustRuntime() === undefined ? 'delivered' : 'recipients'
  return (Reflect.get(claims, names) as ReadonlyMap<string, unknown>).size
}

describe('team result recipient lifecycle', () => {
  it('delivers retained live evidence to a replacement attached session', async () => {
    const team = new AgentTeam()
    const session = (id: string, conversationId: string): TeamSessionPort => ({ definition: { id }, conversationId,
      isRunning: false, inject: () => 1, whenIdle: async () => {}, runPending: async () => {} })
    try {
      team.attach(session('producer', 'producer-conversation'))
      team.attach(session('peer', 'first-conversation'))
      team.recordOutcome('producer', { kind: 'completed', text: 'live evidence' })
      expect(teamInternals(team).takeResults('peer', ['producer'])).toHaveLength(1)
      team.detach('peer')
      team.attach(session('peer', 'replacement-conversation'))

      expect(teamInternals(team).takeResults('peer', ['producer'])).toMatchObject([
        { worker: 'producer', text: 'live evidence' },
      ])
    } finally { await team.dispose() }
  })

  it('lets a replacement recipient read results already read by its closed predecessor', () => {
    const results = new TeamResults()
    const producer = member('producer', 'existing evidence')
    expect(results.take('peer', [producer])).toHaveLength(1)
    expect(results.take('peer', [producer])).toHaveLength(0)

    results.archive(member('peer'))
    results.forget('peer')

    expect(results.take('peer', [producer])).toEqual([
      { worker: 'producer', status: 'completed', text: 'existing evidence' },
    ])
  })

  it('cannot release a follow-up receipt from an older cancelled wait', () => {
    const results = new TeamResults()
    const first = member('producer', 'first')
    const followup = member('producer', 'follow-up')
    const older = results.capture('peer', [first], ['producer'])
    older.close()
    const latest = results.capture('peer', [followup], ['producer'])
    latest.close()

    older.release()
    expect(results.takeReleased('peer', ['producer']).size).toBe(0)
    expect(results.isDelivered('peer', followup)).toBe(true)
    expect(recipientCount(results)).toBe(1)
    expect(results.take('peer', [followup])).toHaveLength(0)

    latest.release()
    expect(recipientCount(results)).toBe(0)
    expect(results.takeReleased('peer', ['producer']).get('producer')).toBe(followup.outcome)
    expect(results.take('peer', [followup])).toMatchObject([{ text: 'follow-up' }])
    expect(results.take('peer', [followup])).toHaveLength(0)
  })

  it('reserves the claim before reading report text that can reenter delivery', () => {
    const results = new TeamResults()
    const reentrant = member('producer')
    let read = false
    Object.defineProperty(reentrant.outcome!, 'text', { get() {
      expect(read).toBe(false)
      read = true
      expect(results.take('peer', [reentrant])).toHaveLength(0)
      return 'reentrant text'
    } })

    expect(results.take('peer', [reentrant])).toMatchObject([{ text: 'reentrant text' }])
    expect(results.take('peer', [reentrant])).toHaveLength(0)
  })

  it('claims later workers at their original iteration point during reentrant delivery', () => {
    const results = new TeamResults()
    const first = member('first')
    const later = member('later')
    Object.defineProperty(first.outcome!, 'text', { get() {
      expect(results.take('peer', [later])).toMatchObject([{ worker: 'later' }])
      return 'reentrant text'
    } })

    expect(results.take('peer', [first, later])).toMatchObject([{ worker: 'first', text: 'reentrant text' }])
  })

  it('keeps exact worker and recipient names across archival eviction and reuse', () => {
    const results = new TeamResults()
    const surrogate = '\ud800'
    const replacement = '\ufffd'
    const original = member(surrogate, 'surrogate')
    const other = { ...original, name: replacement }
    expect(results.take(surrogate, [original, other])).toHaveLength(2)
    expect(results.take(replacement, [original])).toHaveLength(1)
    expect(results.take(surrogate, [original, other])).toHaveLength(0)

    results.archive(original)
    for (let index = 0; index < 256; index++) results.archive(member(`archived-${index}`))
    expect(results.isDelivered(replacement, original)).toBe(false)
    expect(results.take(replacement, [original])).toHaveLength(1)
    expect(results.isDelivered(surrogate, other)).toBe(false)
    expect(results.take(surrogate, [other])).toHaveLength(1)
  })

  it('retires arbitrary recipient names as their only archived worker is evicted', () => {
    const results = new TeamResults()
    const retained = member('active')
    results.take('always-active', [retained])
    for (let index = 0; index < 1_000; index++) {
      const producer = member(`producer-${index}`)
      results.take(`unattached-${index}`, [producer])
      results.take('always-active', [producer])
      results.archive(producer)
    }
    expect(recipientCount(results)).toBe(257)
    expect(results.isDelivered('always-active', retained)).toBe(true)
    expect(results.isDelivered('unattached-0', member('producer-0'))).toBe(false)
  })

  it('clears each closed recipient receipt and preserves live evidence across worker waves', () => {
    const results = new TeamResults()
    const producer = member('producer', 'x'.repeat(64 * 1024))
    for (let index = 0; index < 1_000; index++) {
      const name = `peer-${index}`
      results.take(name, [producer])
      results.archive(member(name))
      expect(results.isDelivered(name, producer)).toBe(false)
    }

    expect(results.retained('peer-999')).toBeDefined()
  })
})
