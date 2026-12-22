import { expect, it } from 'vitest'
import { ManagedWorkerScheduling } from '../../../packages/core/src/agent/team/managed-scheduling-host.ts'
import { defineTool } from '../../../packages/core/src/agent/tool/definition.ts'
import { ProgramResultStore } from '../../../packages/core/src/agent/tool/program-results.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

import { execute } from "./tool-engine-entry.ts"
import type { ToolCallRequest } from '../../../packages/core/src/agent/tool/pipeline-contract.ts'

function privatePackets<T>(run: () => T, publicFreezes = 0): T {
  requireRustRuntime()
  const apply = Reflect.apply
  const calls: string[] = []
  const restore: (() => void)[] = []
  function patch(owner: object, keys: string[]) {
    const target = owner as Record<string, unknown>
    for (const key of keys) {
      const original = target[key]
      if (typeof original !== 'function') continue
      restore.push(() => { target[key] = original })
      target[key] = function (this: unknown, ...args: unknown[]) {
        calls.push(key)
        return apply(original, this, args)
      }
    }
  }
  let result: T
  try {
    patch(Reflect, ['get', 'apply', 'set', 'has', 'ownKeys', 'construct', 'defineProperty'])
    patch(Object, ['getOwnPropertyDescriptor', 'getOwnPropertyDescriptors', 'getPrototypeOf', 'create',
      'defineProperties', 'defineProperty', 'assign', 'keys', 'entries', 'fromEntries', 'hasOwn', 'freeze'])
    patch(JSON, ['stringify', 'parse'])
    patch(Symbol, ['for'])
    patch(Promise, ['resolve', 'reject', 'race', 'withResolvers'])
    patch(Promise.prototype, ['then'])
    patch(Array, ['from', 'isArray'])
    patch(globalThis, ['queueMicrotask', 'WeakRef'])
    patch(Function.prototype, ['bind', 'call'])
    result = run()
  } finally {
    for (const undo of restore.reverse()) undo()
  }
  expect(calls).toEqual(Array(publicFreezes).fill('freeze'))
  return result
}

it('uses private codecs for managed worker dependency setup', () => {
  const workers = new Map([['reader', {}]])
  const dependencies = privatePackets(() => new ManagedWorkerScheduling({ workers } as never).resolveDependencies(['reader']))
  expect(dependencies).toEqual(['reader'])
})

it('uses private codecs when retaining the result of a nested tool round', () => {
  const definition = defineTool({ name: 'read_rows', description: 'Rows.', parameters: { type: 'object' }, execute: () => ({ id: 'r1' }) })
  const store = new ProgramResultStore({ now: () => 0, newHandle: () => 'h1' })
  const result = privatePackets(() => {
    const value = definition.execute!({} as never, {} as never)
    return store.save({
      owner: 'program', value: value as never, definition, schema: 'unchecked',
      provenance: { toolName: 'read_rows', callId: 'outer:1', parentCallId: 'outer' },
    })
  }, 2) // The public retained result and provenance are frozen explicitly.
  expect(result).toEqual({ handle: 'h1' })
})

it('uses captured apply for the engine diagnostic on a non-callable callback', () => {
  const store = new ProgramResultStore({ now: 17 as never })
  const invoke = () => {
    try {
      store.save({ value: {}, owner: 'program' } as never)
    } catch (error) {
      return error
    }
    return undefined
  }
  const original = invoke()
  expect(original).toBeInstanceOf(Error)
  expect(String(privatePackets(invoke))).toBe(String(original))
})

it('uses private intrinsics throughout a synchronous engine tool round', async () => {
  const signal = new AbortController().signal
  const call = { callId: 'call' as ToolCallRequest['callId'], toolName: 'read', rawArguments: '{}' }
  const tool = defineTool({ name: 'read', description: 'Read', parameters: {}, execute: () => 42 })
  const result = await privatePackets(() => execute({ call, tool, args: {} }, 1, 1, signal))
  expect(result.value).toBe(42)
})

it('reads a span method’s own bind getter once and retains its receiver', () => {
  const reads: unknown[] = []
  const spans = new Map()
  const bound = () => {}
  const span = {
    traceparent: 'trace',
    correlation: { traceId: 'trace', spanId: 'span', runId: 'run' },
    end() {},
  }
  Object.defineProperty(span.end, 'bind', {
    get() {
      reads.push(this)
      return function (this: unknown, receiver: unknown) {
        reads.push(this, receiver)
        return bound
      }
    },
  })
  const host = {
    spans, port: {}, performWire: () => span,
    deepFreeze: (value: unknown) => value,
    safeErrorRecord: (error: unknown) => { throw error },
  }
  requireRustRuntime().coreJsGlue('runEffects', ['observe', host, [{ kind: 'open', handle: 1, input: {} }]])
  expect(reads).toEqual([span.end, span.end, span])
  expect(spans.get(1)).toBe(bound)
})
