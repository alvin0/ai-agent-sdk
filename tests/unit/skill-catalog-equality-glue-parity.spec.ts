import { expect, it } from 'vitest'
import { sameCatalogEntry } from '../../packages/core/src/agent/skill/catalog-equality.ts'
import { markCapturedLocator, sameCapturedLocator } from '../../packages/core/src/agent/skill/catalog-revision.ts'
import type { CatalogEntry } from '../../packages/core/src/agent/skill/catalog-entries.ts'
import type { JsonValue } from '../../packages/core/src/primitives/index.ts'
import rows from '../fixtures/parity/skill/catalog-equality-glue.json'

it.each(rows)('replays captured and provider-owned locator equality', row => {
  const summary = { id: 'fixture', name: 'Fixture', description: 'Example', source: 'runtime', provider: 'fixture',
    invocation: { modelInvocable: true, userInvocable: true } }
  const entry = (locator: unknown): CatalogEntry => ({ summary, candidate: { locator } } as CatalogEntry)
  const left = markCapturedLocator(row.left as JsonValue)
  const right = markCapturedLocator(row.right as JsonValue)
  expect(sameCapturedLocator(left, right)).toBe(row.captured)
  expect(sameCatalogEntry(entry(left), entry(right))).toBe(row.equal)
})
