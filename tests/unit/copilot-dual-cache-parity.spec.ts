import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { recordDualCache } from '../fixtures/parity/copilot/dual-cache-replay.ts'

it('replays Copilot cached projections and switches the codec when the router changes its endpoint', () => {
  const fixture = new URL('../fixtures/parity/copilot/dual-cache.json', import.meta.url)
  expect(recordDualCache()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
