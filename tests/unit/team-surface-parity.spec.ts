import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { events, fixture } from './team-progress.fixture.ts'
import { modelReplay } from '../fixtures/parity/team/model-replay.ts'
import { TeamObservation, type TeamObservedSessionOptions } from '../../packages/core/src/agent/team/team-observation.ts'
import type { TeamTimelineEvent } from '../../packages/core/src/agent/team/team-timeline.ts'
import type { AgentTeamMember } from '../../packages/core/src/agent/team/types.ts'
import type { ObservationEvent } from '../../packages/core/src/observation/index.ts'

it('replays a seeded progress schedule with replacement and tool activity', async () => {
  let seed = 147
  const f = fixture({ maxReports: 20, maxDurationMs: 200 }, undefined, {})
  const steps = Array.from({ length: 8 }, (_, index) => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0
    return { advance: 5 + seed % 11, tool: seed % 2 === 0, replace: index === 4 }
  })
  f.start(['a', 'a', 'b'])
  for (const step of steps) {
    if (step.replace) f.progress.configure({ interval_ms: 11 })
    if (step.tool) f.tool({ path: 'src/seed\nfile.ts' })
    await vi.advanceTimersByTimeAsync(step.advance)
  }
  f.progress.stop()
  const actual = { steps, events: events.map(event => ({
    phase: event.phase, reason: event.reason ?? null, elapsedMs: event.elapsedMs, reportsSent: event.reportsSent,
    targets: event.targets, members: event.members.map(member => [member.name, member.toolCalls, member.argumentHint ?? null]),
  })) }
  const file = new URL('../fixtures/parity/team/progress-seeded.json', import.meta.url)
  expect(actual).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})

it('replays a seeded sequence of timeline events and member views', async () => {
  vi.setSystemTime(0)
  const emitted: TeamTimelineEvent[] = []
  const observation = new TeamObservation('seeded-team', event => emitted.push(event), () => true, {
    parentTeamId: 'parent', depth: 1,
  })
  const member = {
    name: 'worker', agentId: 'agent', role: 'peer', kind: 'local', status: 'idle', conversationId: 'conversation',
    deliveries: [],
  } as const satisfies AgentTeamMember
  const port = observation.sessionOptions<TeamObservedSessionOptions>('worker', {}).observation!
  const usage = { reported: { inputTokens: 3 }, coverage: { reported: 1 }, authoritative: true }
  observation.attach(member)
  let seed = 147
  const steps = Array.from({ length: 3 }, (_, i) => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0
    return { runId: 'run-' + i, durationMs: 5 + seed % 11 }
  })
  for (const { runId, durationMs } of steps) {
    const capture = (name: string, phase: string, data = {}) => port.capture({
      name, phase, occurredAt: new Date().toISOString(), correlation: { runId, conversationId: 'conversation' }, data,
    } as unknown as ObservationEvent)
    observation.accepted('worker', 'lead')
    capture('sdk.agent.run', 'start')
    capture('sdk.model.call', 'start')
    await vi.advanceTimersByTimeAsync(durationMs)
    capture('sdk.agent.run', 'end', { status: 'success', durationMs, usage })
    observation.outcome('worker', { kind: 'completed', text: 'answer' })
  }
  const actual = { steps, events: emitted, view: observation.snapshot([member]) }
  const file = new URL('../fixtures/parity/team/timeline-seeded.json', import.meta.url)
  expect(actual).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})


it('replays model tool descriptions and schemas from seeded profiles', () => {
  const file = new URL('../fixtures/parity/team/model-seeded.json', import.meta.url)
  expect(modelReplay()).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
