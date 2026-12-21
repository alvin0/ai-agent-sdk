import { expect, it } from 'vitest'
import { runCoreCapabilityAsync } from '../../packages/core/src/platform/capability-operation.ts'
import { recordCapabilityGlue } from '../fixtures/parity/platform/capability-glue.ts'
import expected from '../fixtures/parity/platform/capability-glue.json'

it('replays capability evidence, thenable evaluation, and thrown identity', async () => {
  expect(await recordCapabilityGlue()).toEqual(expected)
})

it('keeps a caught nullish logger read from escaping a credential operation', async () => {
  const mode = { family: 'core-credential', name: 'read' } as const
  const value = Object.freeze({ ok: true })
  for (const logger of [undefined, null]) {
    const result = runCoreCapabilityAsync(logger as never, mode, undefined, async () => value)
    await expect(result).resolves.toBe(value)
  }
})

it('awaits a native promise without consulting its shadowed then getter', async () => {
  const mode = { family: 'core-credential', name: 'read' } as const
  const reads: string[] = []
  const value = Object.freeze({ ok: true })
  const promise = Object.defineProperty(Promise.resolve(value), 'then', {
    get() {
      reads.push('then')
      throw new Error('Unexpected promise property read')
    },
  })
  await expect(runCoreCapabilityAsync(undefined as never, mode, undefined, () => promise)).resolves.toBe(value)
  expect(reads).toEqual([])
})

it('assimilates a foreign thenable once and preserves the first settlement', async () => {
  const mode = { family: 'core-credential', name: 'read' } as const
  const reads: string[] = []
  const thenable = Object.defineProperty({}, 'then', {
    get() {
      reads.push('then')
      return (resolve: (value: number) => void, reject: (reason: unknown) => void) => {
        reads.push('call')
        resolve(42)
        reject(undefined)
      }
    },
  }) as Promise<number>
  await expect(runCoreCapabilityAsync(undefined as never, mode, undefined, () => thenable)).resolves.toBe(42)
  expect(reads).toEqual(['then', 'call'])
  await expect(runCoreCapabilityAsync(undefined as never, mode, undefined, () => Promise.reject(undefined)))
    .rejects.toBeUndefined()
})
