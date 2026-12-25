import { expect, it, vi } from 'vitest'
import { driveManagedMember } from '../../../packages/core/src/internal/rust-host/drive-managed-member.ts'
import * as effects from '../../../packages/core/src/internal/rust-host/run-engine-effects.ts'
import { fixture } from '../helpers/team-batch-fixture.ts'

function drive(delivery: 'direct' | 'observed', run: () => Promise<unknown>) {
  const { team } = fixture({ leadSessionOptions: { compaction: false } })
  return driveManagedMember(team.lead, { maxEvents: 8, maxBytes: 4096, timeoutMs: 1000 }, () => [], {
    agent: team.lead, worker: { name: 'audit', agentId: 'audit', conversationId: 'audit' },
    catalog: { tools: [] }, driver: { delivery, domain: true },
  } as never, { drive: run, instructions: 'Review.' } as never, new AbortController().signal, () => {})
}

it('accepts private settlement only when no response is observable', async () => {
  await expect(drive('direct', async () => undefined)).resolves.toBeUndefined()
  await expect(drive('observed', async () => undefined)).rejects.toThrow('Missing observed worker response')
})

it.each([false, true])('gives cleanup precedence after a member fault (accepted=%s)', async accepted => {
  const original = new Error('worker failed')
  const runEffects = effects.runEffects
  const cleanup = new Error('close failed')
  const close = vi.fn(async () => { throw cleanup })
  const port = vi.spyOn(effects, 'runEffects').mockImplementationOnce((...args) => {
    const live = runEffects(...args)
    return { ...live, async close() { await live.close(); return close() } }
  })
  try {
    const report = { runId: "worker", traceId: "trace" }
    const pending = drive("direct", async () => {
      if (!accepted) throw original
      return { response: { report }, failure: { kind: "runtime-aborted" } }
    })
    const error = await pending.then(() => undefined, cause => cause)
    if (accepted) {
      expect(error.name).toBe("AgentRunError")
      expect(error.report).toBe(report)
      expect(error.cause).toBe(cleanup)
    } else expect(error).toBe(cleanup)
    expect(close).toHaveBeenCalledOnce()
  } finally { port.mockRestore() }
})

it('settles the managed lead idle wait in the same turn as an inline await', async () => {
  const { team } = fixture()
  const idle = vi.spyOn(team.lead, 'whenIdle').mockResolvedValue(undefined)
  const order: string[] = []
  const pending = team.team.whenIdle('lead').then(() => order.push('idle'))
  const inline = (async () => { await Promise.resolve() })().then(() => order.push('inline'))
  await Promise.all([pending, inline])
  expect(idle).toHaveBeenCalledOnce()
  expect(order).toEqual(['idle', 'inline'])
})
