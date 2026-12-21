import { expect, it } from 'vitest'
import { recordM7Glue } from '../fixtures/parity/testkit/m7-replay.ts'
import recording from '../fixtures/parity/testkit/m7-glue.json'

it('replays the TypeScript conformance report, A2A redirect, and MCP response limit', async () => {
  expect(await recordM7Glue()).toEqual(recording)
})
