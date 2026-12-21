import { describe, expect, it, vi } from 'vitest'
import { createRustHost, runRustTask } from '../../../packages/core/src/internal/rust-host/index.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'
import type { RustTask } from '../../../packages/core/src/internal/rust-runtime/index.ts'

type BatchedTask = RustTask & {
  advance(replies: unknown[] | null, directEmit: boolean): string
  advanceOne(header: number, value: unknown): string
}

function resolveAuth(count: number): BatchedTask {
  return requireRustRuntime().providerHttp(JSON.stringify({
    auxiliary: { operation: 'resolveAuth', count },
  })) as BatchedTask
}

describe('host effect batch transport', () => {
  it.each([1, 8, 64])('uses two polls for a wave of %i completed effects', async count => {
    const task = resolveAuth(count)
    const advance = vi.fn(task.advance.bind(task))
    const legacyPoll = vi.fn(task.poll.bind(task))
    const legacyComplete = vi.fn(task.completeJson.bind(task))
    const free = vi.fn(task.free.bind(task))
    const view = { advance, poll: legacyPoll, completeJson: legacyComplete, free }
    const host = createRustHost({ callbacks: new Map([
      ['scheme', index => ({ index })],
    ]) })
    await expect(runRustTask(view as unknown as RustTask, host)).resolves.toEqual(
      Array.from({ length: count }, (_, index) => ({ index })),
    )
    expect(advance).toHaveBeenCalledTimes(2)
    expect(advance.mock.calls[0]?.[0]).toBeNull()
    expect(advance.mock.calls[1]?.[0]).toHaveLength(count * 3)
    expect(legacyPoll).not.toHaveBeenCalled()
    expect(legacyComplete).not.toHaveBeenCalled()
    expect(free).toHaveBeenCalledOnce()
  })

  it.each([1, 8, 64])('runs an owned task without polling its wrapper for %i effects', async count => {
    const task = resolveAuth(count)
    if (typeof task.runOwned !== 'function') throw new Error('Expected the owned Rust driver')
    const owned = vi.spyOn(task, 'runOwned')
    const poll = vi.spyOn(task, 'poll')
    const advance = vi.spyOn(task, 'advance')
    const advanceOne = vi.spyOn(task, 'advanceOne')
    const host = createRustHost({ callbacks: new Map([['scheme', index => ({ index })]]) })
    await expect(runRustTask(task, host)).resolves.toEqual(
      Array.from({ length: count }, (_, index) => ({ index })),
    )
    expect(owned).toHaveBeenCalledOnce()
    expect(poll).not.toHaveBeenCalled()
    expect(advance).not.toHaveBeenCalled()
    expect(advanceOne).not.toHaveBeenCalled()
  })

  it('rejects a malformed batch without consuming earlier replies', () => {
    const task = resolveAuth(2)
    try {
      expect(JSON.parse(task.advance(null, false)).ops).toHaveLength(2)
      expect(() => task.advance([0, 0, JSON.stringify('first'), 1, 0, '{bad'], false)).toThrow()
      expect(JSON.parse(task.advance([0, 0, JSON.stringify('replacement'), 1, 3, null], false)).done)
        .toEqual({ Ok: ['replacement', null] })
    } finally {
      task.free()
    }
  })

  it('checks the packed header before applying a single reply', () => {
    const task = resolveAuth(1)
    try {
      task.advance(null, false)
      for (const invalid of [-1, 0.5, NaN, Infinity, (0xffffffff + 1) * 8]) {
        expect(() => task.advanceOne(invalid, 'null')).toThrow()
      }
      expect(JSON.parse(task.advanceOne(0, '"value"')).done).toEqual({ Ok: ['value'] })
    } finally {
      task.free()
    }
  })

  it('returns the original host rejection', async () => {
    const original = new Error('host rejection')
    const host = createRustHost({ callbacks: new Map([
      ['scheme', index => index === 1 ? Promise.reject(original) : index],
    ]) })
    await expect(runRustTask(resolveAuth(4), host)).rejects.toBe(original)
  })
})
