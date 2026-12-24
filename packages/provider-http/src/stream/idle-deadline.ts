import { ModelError } from '@alvin0/ai-agent-sdk-core'
import { operation } from '../transport/operation.ts'
import { requireProviderHttpRuntime } from '../transport/bridge.ts'

export interface StreamIdleDeadline {
  readonly activity: () => void
  readonly guard: <T>(source: AsyncIterable<T>) => AsyncGenerator<T>
}

export function createStreamIdleDeadline(
  timeoutMs: number,
  displayName: string,
  teardownTimeoutMs: number,
): StreamIdleDeadline {
  let lastActivity = 0
  const activity = () => { lastActivity = performance.now() }
  const rehydrateError = (error: unknown) =>
    requireProviderHttpRuntime().glue('c1sStreamFault', [error, false], { ModelError })
  const guard = async function* <T>(source: AsyncIterable<T>): AsyncGenerator<T> {
    const iterator = source[Symbol.asyncIterator]()
    let item: IteratorResult<T>
    let exhausted = false
    let failed = false
    activity()
    try {
      const stream = operation<AsyncIterable<unknown>>('idleGuard', {
        activityTime: () => lastActivity,
        async next() {
          item = await iterator.next()
          return item.done === true ? null : true
        },
      }, { rehydrateError }, { timeout: timeoutMs, displayName }, true)
      for await (const _ of stream) yield item!.value
      exhausted = true
    } catch (error) {
      failed = true
      throw error
    } finally {
      const close = iterator.return?.bind(iterator)
      if (!exhausted && close !== undefined) {
        try {
          await operation('closeIdle', { cancel: async () => { await close() } },
            { rehydrateError }, { timeout: teardownTimeoutMs, displayName })
        } catch (error) {
          if (!failed) throw error
        }
      }
    }
  }
  return Object.freeze({ activity, guard })
}
