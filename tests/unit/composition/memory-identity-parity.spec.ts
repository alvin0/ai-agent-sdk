import { describe, expect, it, vi } from 'vitest'
import { memoryStoreKey } from '../../../packages/core/src/composition/memory/key.ts'
import { validateMemoryResumeBinding } from '../../../packages/core/src/composition/memory/resume.ts'
import type { CapturedMemoryBinding } from '../../../packages/core/src/composition/memory/types.ts'
import recording from '../../fixtures/parity/composition/memory-identity.json'

describe('recorded memory identity', () => {
  it.each(recording.keys)('derives the key for $scope', row => {
    const binding = { scope: row.scope } as CapturedMemoryBinding
    const run = () => memoryStoreKey(binding, row.agent, row.conversation)
    if (row.error) expect(run).toThrow(expect.objectContaining(row.error))
    else expect(run()).toBe(row.result)
  })

  it.each(recording.resume)('validates persisted $id with binding $binding', row => {
    const getter = vi.fn(() => { throw new Error('accessor invoked') })
    const snapshot: { memoryBindingId?: unknown } = 'id' in row ? { memoryBindingId: row.id } : {}
    if (row.accessor) Object.defineProperty(snapshot, 'memoryBindingId', { get: getter })
    const binding = row.binding === undefined ? undefined : { bindingId: row.binding } as CapturedMemoryBinding
    const run = () => validateMemoryResumeBinding(snapshot, binding)
    if (row.error) expect(run).toThrow(expect.objectContaining(row.error))
    else expect(run).not.toThrow()
    expect(getter).not.toHaveBeenCalled()
  })
})
