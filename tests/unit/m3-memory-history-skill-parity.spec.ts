import { expect, it } from 'vitest'
import history from '../fixtures/parity/history/m3-js-glue.json'
import memory from '../fixtures/parity/memory/m3-js-glue.json'
import skill from '../fixtures/parity/skill/m3-js-glue.json'
import { recordHistory, recordMemory, recordSkill } from '../support/m3-memory-history-skill.ts'

it('replays the TypeScript history restore, projection, and tool pairing', () => {
  expect(recordHistory()).toEqual(history)
})
it('replays the TypeScript memory configuration and compaction windows', () => {
  expect(recordMemory()).toEqual(memory)
})
it('replays the TypeScript catalog discovery, activation, and tool surface', async () => {
  expect(await recordSkill()).toEqual(skill)
})
