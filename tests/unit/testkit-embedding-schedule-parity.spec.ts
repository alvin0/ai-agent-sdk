import { expect, it } from 'vitest'
import { requireRuntime } from '../../packages/testkit/src/internal/rust-runtime.ts'
import fixture from '../fixtures/parity/testkit/embedding-schedule.json'

it.each(fixture)('replays the TypeScript embedding schedule with failure=$failing', async record => {
  const visited: unknown[] = []
  const error = new Error(record.error ?? undefined)
  const pending = requireRuntime().task('testkit.embedding', null, new Map([
    ['testkit.embeddingCheck', id => {
      visited.push(id)
      if (id === record.failing) throw error
    }],
  ]))
  if (record.error === null) await expect(pending).resolves.toBeNull()
  else await expect(pending).rejects.toBe(error)
  expect(visited).toEqual(record.visited)
})
