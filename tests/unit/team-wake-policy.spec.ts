import { describe, expect, it } from 'vitest'
import { AgentTeam, type TeamSessionPort } from '../../packages/core/src/agent/team/index.ts'

function session(runPending: TeamSessionPort['runPending']): TeamSessionPort {
  return {
    definition: { id: 'worker' }, conversationId: 'worker-conversation', isRunning: false,
    inject: () => 1, whenIdle: async () => undefined, runPending,
  }
}

describe('team wake watermarks', () => {
  it('retains wakes requested reentrantly after a session claims its current watermark', async () => {
    let runs = 0
    const team = new AgentTeam({ onEvent: event => {
      if (event.type === 'member-run-start' && runs === 0) {
        team.wake('worker')
        team.wake('worker')
      }
    } })
    team.attach(session(async () => { runs++; return undefined }))
    try {
      team.wake('worker')
      await team.whenIdle('worker')
      expect(runs).toBe(2)
      expect(team.members()[0]?.status).toBe('idle')
    } finally { await team.dispose() }
  })

  it('publishes cancellation once while unwinding a late wake and admits a subsequent wake', async () => {
    let entered!: () => void
    const started = new Promise<void>(resolve => { entered = resolve })
    let release!: () => void
    const cancelled = new Promise<void>(resolve => { release = resolve })
    let runs = 0
    let notices = 0
    const team = new AgentTeam({ onEvent: event => {
      if (event.type !== 'member-run-cancelled') return
      notices++
      if (notices === 1) team.wake('worker')
    } })
    team.attach(session(async () => {
      if (++runs === 1) { entered(); await cancelled }
      return undefined
    }))
    try {
      team.wake('worker')
      await started
      const unwinding = team.cancel('worker')
      release()
      await unwinding
      await team.whenIdle('worker')
      expect(runs).toBe(1)
      expect(notices).toBe(1)

      team.wake('worker')
      await team.whenIdle('worker')
      expect(runs).toBe(2)
    } finally { await team.dispose() }
  })
})
