import { expect, it } from 'vitest'
import { renderMemory } from '../../packages/core/src/agent/memory/memory-render.ts'
import rows from '../fixtures/parity/memory/memory-render-glue.json'

it.each(rows)('replays the TypeScript memory rendering with a budget of $maxChars', row => {
  type Records = Parameters<typeof renderMemory>[0]
  const records = new Map(row.input.map(item => [item.id, item])) as Records
  const rendered = renderMemory(records, row.maxChars)
  expect(Array.from({ length: rendered.length }, (_, index) => rendered.charCodeAt(index))).toEqual(row.output)
})
