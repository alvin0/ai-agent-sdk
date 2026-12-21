import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { recordProtocolClient } from '../fixtures/parity/mcp/protocol-client-replay.ts'

it('replays MCP connection admission, catalog publication, callback identity and close', async () => {
  const fixture = new URL('../fixtures/parity/mcp/protocol-client.json', import.meta.url)
  expect(await recordProtocolClient()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
