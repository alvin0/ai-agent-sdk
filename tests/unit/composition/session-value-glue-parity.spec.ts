import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { replaySessionValue } from '../../fixtures/parity/composition/session-value.ts'

it('replays a session lease, cancellable idle wait and shared close promise', async () => {
  const fixture = new URL('../../fixtures/parity/composition/session-value.json', import.meta.url)
  expect(await replaySessionValue()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
