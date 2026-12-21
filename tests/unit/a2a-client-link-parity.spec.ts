import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { recordClientLink } from '../fixtures/parity/a2a/client-link-replay.ts'

it('replays linked A2A request bytes, remembered context and borrowed unlink', async () => {
  const fixture = new URL('../fixtures/parity/a2a/client-link.json', import.meta.url)
  expect(await recordClientLink()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
