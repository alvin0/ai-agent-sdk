import { expect, it, vi } from 'vitest'
import { ProgramWaits } from '../../packages/core/src/agent/tool/program-waits.ts'

it('isolates throwing wait observers on start, replay and final release', () => {
  const waits = new ProgramWaits()
  const fail = () => { throw new Error('observer failed') }
  waits.subscribe(fail)
  const seen: boolean[] = []
  waits.subscribe(waiting => seen.push(waiting))
  const first = waits.start()
  const second = waits.start()
  const unsubscribe = waits.subscribe(() => fail())
  const late: boolean[] = []
  waits.subscribe(waiting => late.push(waiting))
  first()
  first()
  expect(seen).toEqual([true])
  second()
  unsubscribe()
  expect(late).toEqual([true, false])
  const next: boolean[] = []
  waits.subscribe(waiting => next.push(waiting))
  waits.start()()
  expect(seen).toEqual([true, false, true, false])
  expect(next).toEqual([true, false])
})

it('resumes with the remaining active time across successive waits', () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
  try {
    const waits = new ProgramWaits()
    const expire = vi.fn()
    const dispose = waits.timer(400, expire)
    for (let i = 0; i < 3; i++) {
      vi.advanceTimersByTime(100)
      const resume = waits.start()
      vi.advanceTimersByTime(700)
      resume()
    }
    vi.advanceTimersByTime(99)
    expect(expire).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(expire).toHaveBeenCalledTimes(1)
    dispose()
  } finally { vi.useRealTimers() }
})
