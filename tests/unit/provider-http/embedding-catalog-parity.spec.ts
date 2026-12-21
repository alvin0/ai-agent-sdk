import { expect, it } from 'vitest'
import {
  embeddingCatalogModelInfo,
  resolvedEmbeddingCatalogModelInfo,
  type EmbeddingCatalogModel,
} from '../../../packages/provider-http/src/transport/embedding-connection.ts'
import recorded from '../../fixtures/parity/provider-http/embedding-catalog.json'

const { provider, missing, expected } = recorded
const model = recorded.model as EmbeddingCatalogModel

it('replays the listed, resolved, and unknown embedding metadata recorded in TypeScript', () => {
  expect(embeddingCatalogModelInfo(provider, model)).toEqual(expected.listed)
  expect(resolvedEmbeddingCatalogModelInfo(provider, model.id, [model])).toEqual(expected.resolved)
  expect(resolvedEmbeddingCatalogModelInfo(provider, missing, [model])).toEqual(expected.missing)
})

it('preserves capability identities and touches only the first matching catalog entry', () => {
  const skipped: EmbeddingCatalogModel = {
    id: 'skipped',
    get compatibilityIdentity(): string { throw new Error('unselected details were read') },
  }
  const untouched: EmbeddingCatalogModel = {
    get id(): string { throw new Error('read past the matched entry') },
    compatibilityIdentity: 'unused',
  }
  const listed = embeddingCatalogModelInfo(provider, model)
  const resolved = resolvedEmbeddingCatalogModelInfo(provider, model.id, [skipped, model, untouched])
  if (resolved.dimensions.state !== 'supported') throw new Error('Expected a declared list of dimensions')
  expect(resolved.dimensions.value).toBe(model.dimensions)
  expect(resolved.inputTypes).toBe(listed.representation)
  expect(resolved.purposeHandling).toBe(listed.purposeHandling)
  expect(Object.isFrozen(resolved.dimensions)).toBe(true)
})
