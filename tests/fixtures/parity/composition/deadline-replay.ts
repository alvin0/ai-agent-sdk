import { atDeadline, BoundaryFailure } from '../../../../packages/core/src/composition/lifecycle/bounded.ts'
import { createRuntimePlatform } from '../../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../../packages/core/src/platform/resources.ts'

export async function recordDeadlines() {
  return await Promise.all(['ok', 'pre-aborted', 'pre-expired', 'late-start', 'late-result', 'throw'].map(async action => {
    let now = action === 'pre-expired' ? 10 : 0
    const resources = new RuntimeResources({ ...createRuntimePlatform(), monotonicNow: () => now })
    const controller = new AbortController()
    const safe = new Error('fixture cause')
    const raw = new Error('fixture callback')
    let call = false, sanitized = false, signal: AbortSignal | undefined
    if (action === 'pre-aborted') controller.abort()
    try {
      const pending = atDeadline(resources, 10, current => {
        call = true
        signal = current
        if (action === 'late-result') now = 10
        if (action === 'throw') throw raw
        return 17
      }, { caller: controller.signal, sanitizeFailure(error) {
        sanitized = error === raw
        return safe
      } })
      if (action === 'late-start') now = 10
      try {
        const value = await pending
        return { action, call, value, aborted: signal?.aborted ?? false }
      } catch (error) {
        if (!(error instanceof BoundaryFailure)) throw error
        return { action, call, reason: error.reason, aborted: signal?.aborted ?? false,
          sanitized, safeCause: error.cause === safe }
      }
    } finally { resources.close() }
  }))
}
