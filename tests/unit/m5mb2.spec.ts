import { expect, it, vi } from 'vitest'
import { callSyncEffect, runRustPolicy } from '../../packages/core/src/internal/rust-host/policy.ts'
import { compositionSteps, compositionTask, scalar } from '../../packages/core/src/internal/rust-host/composition.ts'
import { linkedMemory } from '../../packages/core/src/internal/rust-host/run-engine-memory.ts'
import { TOOL_ERROR_CODES } from '../../packages/core/src/agent/tool/errors.ts'
import { resolveCatalogPolicy } from '../../packages/core/src/composition/model-catalog/options.ts'

it.each([null, undefined])('never falls through to a released port on %s', empty => {
  const access = vi.fn()
  const detached = { snapshot: () => empty, remember: () => empty, render: () => empty, forget: () => empty }
  const memory = linkedMemory(new Proxy({} as never, { get: access }), () => detached as never)
  expect(memory.snapshot()).toBe(empty)
  expect(memory.remember({ kind: 'fact', content: 'x' })).toBe(empty)
  expect(memory.forget('id')).toBe(empty)
  expect(memory.render()).toBe(empty)
  expect(access).not.toHaveBeenCalled()
})

it.each(['Err', 'error'])('keeps class precedence, codes and callback identity in %s', encoding => {
  const invoke = (name: string, restore: () => unknown) => {
    const binding = () => JSON.stringify({ [encoding]: { name, message: 'failed', code: 'TEST' } })
    return encoding === 'Err' ? runRustPolicy(binding, '', null, undefined, restore)
      : callSyncEffect(binding, '', null, undefined, restore)
  }
  const restored = Object.freeze(new Error('domain'))
  for (const Constructor of [RangeError, TypeError]) {
    try { invoke(Constructor.name, () => restored) } catch (error) { expect(error).toBe(restored) }
    expect(() => invoke(Constructor.name, () => undefined)).toThrow(Constructor)
    expect(() => invoke(Constructor.name, () => undefined)).toThrow(expect.objectContaining({ code: 'TEST' }))
  }
  expect(() => invoke('Other', () => undefined)).toThrow(expect.objectContaining({ message: 'failed', code: 'TEST' }))
  expect.assertions(8)
  try { invoke('Other', () => restored) } catch (error) { expect(error).toBe(restored) }
})

it('carries negative zero and bigint through the scalar transport without coercing strings', () => {
  expect(scalar(123456789012345678901n)).toEqual({ type: 'bigint', value: '123456789012345678901' })
  expect(scalar('-0')).toBe('-0')
  expect(resolveCatalogPolicy({ freshTtlMs: -0 }).freshTtlMs).toBe(-0)
  expect(() => resolveCatalogPolicy({ freshTtlMs: 1n as never })).toThrow(RangeError)
  runRustPolicy((_operation, input) => {
    expect(JSON.parse(input)).toBe(-0)
    return '{"Ok":null}'
  }, 'test', scalar(-0))
})

it('transports absent composition task input and ignores inherited effects', async () => {
  const invoke = vi.fn((_payload: unknown) => null)
  await expect(compositionTask('memoryPersistence', undefined, 'composition', invoke))
    .resolves.toEqual({ status: 'loaded', revision: null })
  expect(invoke.mock.calls.map(([payload]) => payload)).toEqual([
    ['begin', null], ['invoke', null], ['succeeded', 'loaded'],
  ])
  const inherited = vi.fn(() => null)
  const effects = Object.create({ get begin() { return inherited() } }) as Record<string, () => unknown>
  await expect(compositionSteps('memoryPersistence', effects)).rejects.toBeDefined()
  expect(inherited).not.toHaveBeenCalled()
})

it('exposes the frozen 65bdc1d4 tool code table', () => {
  expect(Object.isFrozen(TOOL_ERROR_CODES)).toBe(true)
  expect(TOOL_ERROR_CODES).toEqual({
    UNKNOWN_TOOL: 'UNKNOWN_TOOL',
    INVALID_ARGUMENTS: 'INVALID_ARGUMENTS',
    MALFORMED_ARGUMENTS: 'MALFORMED_ARGUMENTS',
    TIMEOUT: 'TOOL_TIMEOUT',
    ABORTED: 'TOOL_ABORTED',
    ABORTED_BEFORE_DISPATCH: 'TOOL_ABORTED_BEFORE_DISPATCH',
    DENIED: 'TOOL_DENIED',
    INVALID_RESULT: 'INVALID_TOOL_RESULT',
    FAILED: 'TOOL_FAILED',
    BUDGET_EXHAUSTED: 'TOOL_BUDGET_EXHAUSTED',
    CHECKPOINT_FAILED: 'CHECKPOINT_FAILED',
    TEARDOWN_TIMEOUT: 'TOOL_TEARDOWN_TIMEOUT',
  })
})
