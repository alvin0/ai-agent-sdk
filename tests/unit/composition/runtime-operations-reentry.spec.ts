import { expect, it } from 'vitest'
import { RuntimeOperations } from '../../../packages/core/src/composition/lifecycle/operations.ts'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'

it('rechecks admission after a platform callback closes the runtime during acquisition', async () => {
  const platform = createRuntimePlatform()
  let beginClose: (() => void) | undefined
  const resources = new RuntimeResources({
    ...platform,
    controller() {
      beginClose?.()
      return platform.controller()
    },
  })
  const operations = new RuntimeOperations(resources)
  let close: ReturnType<RuntimeOperations['beginClose']> | undefined
  beginClose = () => { close = operations.beginClose({ timeoutMs: 10 }) }
  expect(() => operations.acquire('agent-run', { timeoutMs: 100 })).toThrow(
    expect.objectContaining({ code: 'RUNTIME_CLOSING' }),
  )
  expect(operations.activeCount).toBe(0)
  expect(resources.pendingTimers).toBe(0)
  expect(resources.pendingListeners).toBe(0)
  await expect(close).resolves.toMatchObject({ activeRunsAtClose: 0, quiescenceEnd: 'settled' })
  operations.finishClose()
})

it('preserves synchronous publish errors and allows recovery on the same lease', async () => {
  const operations = new RuntimeOperations(new RuntimeResources(createRuntimePlatform()))
  const lease = operations.acquire('model-catalog')
  const original = new Error('commit failed')
  let error: unknown
  try {
    lease.publish(() => { throw original })
  } catch (failure) { error = failure }
  expect(error).toBe(original)
  expect(lease.publish(() => {})).toBe(true)
  lease.settle()
  lease.settle()
  expect(lease.publish(() => {})).toBe(false)
  await operations.beginClose({ timeoutMs: 10 })
  operations.finishClose()
})
