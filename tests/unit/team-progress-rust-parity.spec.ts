import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { events, fixture } from './team-progress.fixture.ts'

it('keeps progress cadence and a single stop across fake-clock activity', async () => {
  const options = { maxReports: 3, maxDurationMs: 30, stalledIntervals: 10 }
  const f = fixture(options, undefined, {})
  const configured = f.progress.configure({ interval_ms: 1, targets: ['a', 'a', 'b'] })
  const steps = [{ advance: 10 }, { hint: 'src/first\nfile.ts', advance: 10 }, { advance: 10 }]
  for (const step of steps) {
    if (step.hint) f.tool({ path: step.hint })
    await vi.advanceTimersByTimeAsync(step.advance)
  }
  const actual = { options, steps, configured, events: events.map(event => ({
    phase: event.phase, reason: event.reason ?? null, elapsedMs: event.elapsedMs, reportsSent: event.reportsSent,
    members: event.members.map(member => ({ name: member.name, toolCalls: member.toolCalls,
      hint: member.argumentHint ?? null })),
  })) }
  const file = new URL('../fixtures/parity/team/progress.json', import.meta.url)
  expect(actual).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
