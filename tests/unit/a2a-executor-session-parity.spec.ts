import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { recordExecutorSessions } from '../fixtures/parity/a2a/executor-session-replay.ts'

it('replays retained A2A sessions, terminal events, and executor disposal', async () => {
  const fixture = new URL('../fixtures/parity/a2a/executor-session.json', import.meta.url)
  expect(await recordExecutorSessions()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
