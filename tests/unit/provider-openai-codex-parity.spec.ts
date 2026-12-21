import { readFile } from 'node:fs/promises'
import { expect, it } from 'vitest'
import { replayCodex } from '../fixtures/parity/provider-codex/replay.ts'
import { replayEmbedding } from '../fixtures/parity/provider-openai/replay.ts'

it.each([
  ['provider-codex', replayCodex],
  ['provider-openai', replayEmbedding],
] as const)('replays the TypeScript %s recording', async (area, replay) => {
  const result = await replay()
  const target = new URL(`../fixtures/parity/${area}/wire.json`, import.meta.url)
  expect(result).toEqual(JSON.parse(await readFile(target, 'utf8')))
})
