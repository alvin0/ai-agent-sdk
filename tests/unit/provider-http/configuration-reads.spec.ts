import { expect, it } from 'vitest'
import { snapshotConfiguration } from '../../../packages/provider-http/src/configurable/configuration-snapshot.ts'

it('captures the selected catalog and optional records in configuration spread order', () => {
  const reads: string[] = []
  let header = 0
  const marker = Symbol('marker')
  const options = {
    get models() { reads.push('models'); return [] },
    get auth() { reads.push('auth'); return {} },
    get headers() { reads.push('headers'); return { value: String(++header) } },
    get baseHeaders() { reads.push('base'); return {} },
    get query() { reads.push('query'); return () => ({}) },
    get body() { reads.push('body'); return {} },
    get [marker]() { reads.push('symbol'); return 'kept' },
  }
  const snapshot = snapshotConfiguration(options as never)
  expect(reads).toEqual([
    'models', 'models',
    'models', 'auth', 'headers', 'base', 'query', 'body', 'symbol',
    'auth', 'headers', 'headers', 'headers', 'base', 'base', 'query', 'query', 'body', 'body',
  ])
  expect(snapshot.headers).toEqual({ value: '4' })
  expect(Object.isFrozen(snapshot.headers)).toBe(true)
  expect(Reflect.get(snapshot, marker)).toBe('kept')
})

it('stops on an invalid size before invoking a catalog getter', () => {
  const options = { maxCatalogModels: 0, get models() { throw new Error('late catalog read') } }
  expect(() => snapshotConfiguration(options as never)).toThrow(/maxCatalogModels/)
})
