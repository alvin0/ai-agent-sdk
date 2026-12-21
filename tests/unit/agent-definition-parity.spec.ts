import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { replay } from '../fixtures/parity/agent-definition/replay.ts'
import { replaySession } from '../fixtures/parity/agent-definition/session.ts'

it('replays the recorded agent definition, context, hook and trace behavior', async () => {
  const file = new URL('../fixtures/parity/agent-definition/recording.json', import.meta.url)
  const actual = JSON.stringify(await replay(), null, 2) + '\n'
  expect(JSON.parse(actual)).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})


it('replays handle settlement and snapshot resume from the original session', async () => {
  const file = new URL('../fixtures/parity/agent-definition/session.json', import.meta.url)
  expect(await replaySession()).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
