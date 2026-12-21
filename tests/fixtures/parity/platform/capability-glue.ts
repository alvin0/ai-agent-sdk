import { beginCoreCapabilityOperation, runCoreCapabilityAsync, runCoreCapabilityMaybeAsync,
  runCoreCapabilitySync } from '../../../../packages/core/src/platform/capability-operation.ts'
import { bindRuntimeLoggerPlatform } from '../../../../packages/core/src/platform/logger-platform.ts'
import type { SdkLogger } from '../../../../packages/core/src/logging/types.ts'

export async function recordCapabilityGlue() {
  let clock = 0
  let next = 0
  const events: unknown[] = []
  const effects: string[] = []
  const mode = { family: 'core-memory-store', name: 'load' } as const
  const error = Object.assign(new Error('fixture'), { code: 'FIXTURE' })
  const logger = {
    info(message, data) { events.push({ message, data }) },
    error(message, data) { events.push({ message, data }) },
  } as SdkLogger
  bindRuntimeLoggerPlatform(logger, {
    monotonicNow: () => ++clock,
    wallNow: () => 0,
    randomHex: () => (++next).toString(16).padStart(32, '0'),
    controller: () => new AbortController(),
    after: () => () => undefined,
  })
  const operation = beginCoreCapabilityOperation(logger, mode.family, mode.name)
  operation.success()
  operation.fail(error)
  try {
    runCoreCapabilitySync(logger, mode, undefined, () => { throw error })
  } catch (thrown) {
    effects.push(thrown === error ? 'same exception' : 'different exception')
  }
  const thenable = {
    get then() {
      effects.push('read then')
      return (resolve: (value: string) => void) => {
        effects.push('called then')
        resolve('value')
      }
    },
  }
  const pending = runCoreCapabilityMaybeAsync(logger, mode, undefined, () => thenable)
  effects.push('returned')
  effects.push(await (pending as unknown as Promise<string>))

  const cancelled = new AbortController()
  try {
    await runCoreCapabilityAsync(logger, mode, cancelled.signal, async () => {
      cancelled.abort(error)
      return 'discarded'
    })
  } catch (thrown) {
    effects.push(thrown === error ? 'same abort reason' : 'different abort reason')
  }
  return { events, effects }
}
