import { expect, it } from 'vitest'
import type { RuntimeAdapterRegistration } from '../../packages/core/src/runtime/model-stream.ts'
import { createRegistryAdapterStore } from '../../packages/core/src/runtime/registry-topology.ts'
import recording from '../fixtures/parity/runtime/registry-adapter-store.json'

it('replays recorded route membership and preserves registration references', () => {
  const store = createRegistryAdapterStore()
  const registrations = new Map<string, RuntimeAdapterRegistration>()
  for (const row of recording) {
    switch (row.op) {
      case 'set': {
        const registration = { provider: { id: row.id! } } as RuntimeAdapterRegistration
        registrations.set(row.id!, registration)
        store.set(row.route!, registration)
        break
      }
      case 'has':
        expect(store.has(row.route!)).toBe(row.result)
        break
      case 'get':
        expect(store.get(row.route!)).toBe(registrations.get(row.result as string))
        break
      case 'values': {
        const actual = Array.from(store.values())
        const expected = (row.result as string[]).map(id => registrations.get(id))
        expect(actual).toHaveLength(expected.length)
        actual.forEach((registration, index) => expect(registration).toBe(expected[index]))
        break
      }
      case 'delete':
        store.delete(row.route!)
        break
    }
  }
})
