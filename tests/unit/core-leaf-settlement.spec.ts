import { describe, expect, it } from 'vitest'
import { waitForSettlement } from '../../packages/core/src/async/settlement.ts'
import recording from '../fixtures/parity/async/settlement.json'

describe('bounded settlement parity', () => {
  it.each(recording)('waits for a $promise promise with a $delay ms bound', async row => {
    const pending = row.promise === 'fulfilled' ? Promise.resolve() :
      row.promise === 'rejected' ? Promise.reject(new Error('fixture rejection')) : new Promise(() => {})
    const result = waitForSettlement(pending, row.delay)
    if (row.error !== undefined) await expect(result).rejects.toThrow(row.error.message)
    else await expect(result).resolves.toBe(row.result)
  })
})
