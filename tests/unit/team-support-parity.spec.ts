import { expect, it } from 'vitest'
import recorded from '../fixtures/parity/team/support.json'
import { responseFailure, recordWakeResponse, teamTimeouts, waitToolSchema } from '../../packages/core/src/agent/team/team-support.ts'

it('replays wake failure classification, structured results, and timeout guidance', () => {
  const responses = [
    { text: 'working', yielded: true, completed: false, outcome: { completion: { source: 'yield' } } },
    { text: 'partial', outcome: { completed: false, reason: { kind: 'error', failure: { message: 'offline' } } } },
    { text: '', stopReason: { kind: 'usage-unavailable' } },
    { text: 'answer', completion: { source: 'legacy' } },
    { text: 'answer', outcome: { completion: null }, completion: { source: 'fallback' } },
    { completed: false },
    null,
  ]
  const outcomes = responses.map(response => {
    const member: { outcome?: unknown } = {}
    const failure = responseFailure(response) ?? null
    recordWakeResponse(member as never, response)
    return { response, failure, outcome: member.outcome }
  })
  const timeouts = [{}, { waitTimeoutMs: 50 }, { waitTimeoutMs: 30, minWaitTimeoutMs: 15, operationTimeoutMs: 7 }]
    .map(options => {
      const values = teamTimeouts(options, 100)
      const schema = waitToolSchema(values.waitTimeoutMs, values.minWaitTimeoutMs)
      return { options, values, description: schema.properties.timeoutMs.description }
    })
  const actual = { outcomes, timeouts }
  expect(actual).toEqual(recorded)
})
