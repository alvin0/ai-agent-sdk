import { runOptionalHook } from '../../../../packages/core/src/agent/loop/turn/hooks.ts'
import { positiveFinite, positiveSafeInteger, timerMs } from '../../../../packages/core/src/agent/loop/turn/config.ts'
import type { RunTurnOptions } from '../../../../packages/core/src/agent/loop/turn/types.ts'

export const seed = 0x43d55b1b

export function schedule(initial: number) {
  let state = initial
  return Array.from({ length: 24 }, (_, index) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    const kind = (['success', 'throw', 'abort', 'timeout', 'teardown'] as const)[state % 5]!
    return { index, kind }
  })
}

export async function replayHook({ index, kind }: ReturnType<typeof schedule>[number]) {
  const controller = new AbortController()
  const events: string[] = []
  const thrown = { index }
  const options = {
    hookTimeoutMs: kind === 'timeout' || kind === 'teardown' ? 1 : 'auto',
    hookTeardownTimeoutMs: 20,
    accounting: {
      startOperation() { events.push('start'); return 'hook' },
      endOperation(_id: string, status: string) { events.push(status) },
    },
  } as unknown as RunTurnOptions
  try {
    const value = await runOptionalHook(({ signal }) => {
      events.push('callback')
      if (kind === 'throw') throw thrown
      if (kind === 'success') return index
      return new Promise<number>(resolve => {
        signal.addEventListener('abort', () => {
          events.push(signal.reason?.name ?? 'caller')
          if (kind !== 'teardown') resolve(index)
        }, { once: true })
        if (kind === 'abort') queueMicrotask(() => controller.abort(thrown))
      })
    }, [{ signal: controller.signal }], options, { signal: controller.signal, name: 'fixture' })
    return { events, value }
  } catch (error) {
    const fault = error as Error & { code?: string; cause?: unknown }
    return { events, code: fault.code, message: fault.message,
      original: error === thrown || fault.cause === thrown }
  }
}

export function replayLimits() {
  const validators = { positiveFinite, positiveSafeInteger, timerMs }
  return Object.entries(validators).flatMap(([kind, validate]) =>
    [-1, 0, 0.25, 1, 2_147_483_647, 2_147_483_648, Number.MAX_SAFE_INTEGER + 1, Infinity, NaN].map(value => {
      const input = { kind, value: String(value) }
      try { return { ...input, output: validate(value, 'limit') } }
      catch (error) { return { ...input, error: (error as Error).message } }
    }))
}
