import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { defineAgent } from '../../../packages/core/src/agent/define/definition.ts'
import { toolCallback } from '../../../packages/core/src/agent/tool/rust-tool.ts'
import { createTraceIndex } from '../../../packages/core/src/agent/trace/trace-index.ts'
import * as executor from '../../../packages/core/src/internal/rust-host/index.ts'
import { AbortRace } from '../../../packages/core/src/stream/abort-race.ts'

it('aborts every outstanding read even if a sibling already settled', async () => {
  const controller = new AbortController()
  const reason = {}
  const convert = vi.fn((cause: unknown) => cause)
  const race = new AbortRace(controller.signal, convert)
  const settled = race.next(Promise.resolve(42))
  let reject!: (cause: unknown) => void
  const pending = new Promise<number>((_, fail) => { reject = fail })
  const a = race.next(pending)
  const b = race.next(pending)
  expect(await settled).toBe(42)
  controller.abort(reason)
  reject(new Error('late failure'))
  await expect(a).rejects.toBe(reason)
  await expect(b).rejects.toBe(reason)
  expect(convert).toHaveBeenCalledTimes(1)
  race.dispose()
})

it('guards a released span index and frees the carrier at most once', () => {
  const index = createTraceIndex()
  const id = 'span' as Parameters<typeof index.open>[0]
  expect(index.open(id, null)).toBe(0)
  index.free?.()
  index.free?.()
  expect(() => index.open(id, null)).toThrow('Trace index has been released')
  expect(() => index.latest(id)).toThrow('Trace index has been released')
})

it('documents the model actually selected by Rust when no model is specified', () => {
  const file = new URL('../../../packages/core/src/agent/define/definition.ts', import.meta.url)
  const source = readFileSync(file, 'utf8')
  const model = defineAgent({ id: 'default-check', instructions: 'Offline only.' }).model
  expect(source).toContain('Provider model id; defaults to `' + model + '`.')
})

it('distinguishes callback completion with undefined from missing callback dispatch', async () => {
  await expect(toolCallback('execute', () => undefined)).resolves.toBeUndefined()
  const error = new Error('original')
  await expect(toolCallback('approve', () => { throw error })).rejects.toBe(error)
  const callback = vi.fn()
  const task = vi.spyOn(executor, 'runRustTask').mockResolvedValueOnce(null)
  try {
    await expect(toolCallback('spill', callback)).rejects.toThrow('Tool task completed without invoking its callback')
    expect(callback).not.toHaveBeenCalled()
  } finally { task.mockRestore() }
})
