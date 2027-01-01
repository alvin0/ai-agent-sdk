import { ModelRegistry as SourceRegistry } from '../../../packages/core/src/runtime/registry.ts'
import { expect, it, vi } from 'vitest'
import {
  createTextMessage, ModelAdapter, ModelRegistry, type GenerateOptions, type ModelInvocationContext, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { History, runTurn } from '@alvin0/ai-agent-sdk-core/agent'
import { endLifecycleEffect } from '../../../packages/core/src/internal/rust-host/run-lifecycle-admission.ts'
import { nextSessionCommand } from '../../../packages/core/src/internal/rust-host/run-publication.ts'
import { linkedMemory } from '../../../packages/core/src/internal/rust-host/run-engine-memory.ts'
import { modelInput } from '../../../packages/core/src/internal/rust-host/run-model-input.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

function expectTypeError(invoke: () => unknown, message: string | RegExp) {
  let error: unknown
  try { invoke() } catch (caught) { error = caught }
  expect(error).toBeInstanceOf(TypeError)
  const actual = (error as TypeError).message
  if (typeof message === "string") expect(actual).toBe(message)
  else expect(actual).toMatch(message)
}

// The package minifier renames local receivers. Pin the source names and
// also exercise the package, allowing only the identifier to vary.
it.each(['source', 'package'])('preserves %s route diagnostics without getter replay', build => {
  const source = build === 'source'
  const registry = source ? new SourceRegistry() : new ModelRegistry()
  const iterableError = source ? 'next is not iterable' : /^[\w$]+ is not iterable$/
  const register = (providers: unknown, adapter: unknown) =>
    registry.registerAdapter(providers as string[],
      adapter as Parameters<SourceRegistry["registerAdapter"]>[1] & ModelAdapter)
  for (const value of [null, undefined]) {
    expectTypeError(() => register(value, {}), `Cannot read properties of ${value} (reading 'length')`)
    expectTypeError(() => register(['p'], value), `Cannot read properties of ${value} (reading 'providerInfo')`)
    expectTypeError(() => register(['p'], { providerInfo: () => value }),
      `Cannot read properties of ${value} (reading 'id')`)
  }
  const iter = vi.fn(() => undefined)
  expectTypeError(() => register({ get [Symbol.iterator]() { return iter() } }, {}), iterableError)
  expect(iter).toHaveBeenCalledOnce()
  const read = vi.fn(() => 4)
  expectTypeError(() => register(['p'], { get providerInfo() { return read() } }),
    'Function.prototype.apply was called on 4, which is a number and not a function')
  expect(read).toHaveBeenCalledOnce()
  const retry = vi.fn(() => undefined)
  const adapter = { providerInfo: () => ({ id: 'p', name: 'p' }), get providerRetryPolicy() { return retry() } }
  expectTypeError(() => register(['p'], adapter),
    source ? 'adapter.providerRetryPolicy is not a function' : /^[\w$]+\.providerRetryPolicy is not a function$/)
  expect(retry).toHaveBeenCalledOnce()
  const release = register(['p'], { ...adapter, providerRetryPolicy() {} })
  try {
    expect([release.name, release.length, release.replace.name, release.replace.length]).toEqual(['release', 0, '', 1])
    expectTypeError(() => release.replace(undefined as never), iterableError)
    expect(registry.listProviders()).toEqual([{ id: 'p', name: 'p' }])
  } finally { release() }
})

it('uses live JSON and freeze methods after runtime initialization for linked memory and model input', () => {
  requireRustRuntime()
  const memory = linkedMemory({
    memorySnapshot: () => '{"items":[]}',
    memoryRemember: () => '{"id":"memo"}',
  } as never, () => undefined)
  const seed = { kind: 'fact' as const, content: 'remember' }
  const freeze = vi.spyOn(Object, 'freeze')
  const stringify = vi.spyOn(JSON, 'stringify')
  try {
    memory.remember(seed)
    const items = memory.items()
    const request = modelInput({ provider: 'p', model: 'gpt-6-luna' }, { messages: [] })
    expect(stringify.mock.calls.map(([input]) => input?.seed)).toContainEqual(seed)
    expect(freeze.mock.calls.some(([input]) => input === items)).toBe(true)
    expect(freeze.mock.calls.some(([input]) => input === request.messages)).toBe(true)
  } finally {
    freeze.mockRestore()
    stringify.mockRestore()
  }
})

it('keeps turn start and direct transport attempts visible to JSON and freeze instrumentation', async () => {
  const signatures: [string, number][] = []
  let attempt: unknown
  let report: unknown
  class Adapter extends ModelAdapter {
    override providerInfo(id: string) { return { id, name: id } }
    override async *stream(options: GenerateOptions, context?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
      const handle = await context?.startProviderAttempt?.({
        provider: options.provider, model: options.model, method: 'POST', origin: 'https://example.invalid',
      })
      for (const fn of [
        context?.declareProviderAttemptAccounting, context?.recordProviderRetry,
        context?.startProviderAttempt, handle?.end,
      ]) {
        if (fn) signatures.push([fn.name, fn.length])
      }
      attempt = handle
      report = handle?.end({ status: 'success', dispatchState: 'sent' })
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Done' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  Object.defineProperty(Adapter.prototype,
    Symbol.for('@alvin0/ai-agent-sdk/provider-http-history-packet'), { value: true })
  const registry = new ModelRegistry()
  const release = registry.registerAdapter(['offline'], new Adapter())
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Check') })
  const freeze = vi.spyOn(Object, 'freeze')
  const stringify = vi.spyOn(JSON, 'stringify')
  const parse = vi.spyOn(JSON, 'parse')
  try {
    for await (const event of runTurn({ config: { provider: 'offline', model: 'gpt-6-luna' }, registry, history })) {
      if (event.type === 'turn-end') expect(event.outcome.text).toBe('Done')
    }
    expect(attempt).toBeDefined()
    expect(report).toBeDefined()
    expect(signatures).toEqual([
      ['declareProviderAttemptAccounting', 0], ['recordProviderRetry', 0], ['startProviderAttempt', 1], ['end', 1],
    ])
    expect(stringify.mock.calls.some(([value]) => value?.command?.retainMessages === true)).toBe(true)
    expect(stringify.mock.calls.some(([value]) =>
      value?.origin === 'https://example.invalid' && value.terminal)).toBe(true)
    expect(freeze.mock.calls.some(([value]) => value === attempt)).toBe(true)
    expect(parse.mock.results.some(result => result.value === report)).toBe(true)
  } finally {
    freeze.mockRestore()
    stringify.mockRestore()
    parse.mockRestore()
    release()
  }
})

it('reads publication methods before arguments and preserves the receiver', () => {
  const log: string[] = []
  const failure = new Error('argument failed')
  const packet = {
    get retireToolTimers() { log.push('timers'); return [] },
    get modelToolSlots(): never { log.push('slots'); throw failure },
  }
  const port = {
    get retireToolTimers() {
      log.push('read timers')
      return function (this: unknown) { log.push(this === port ? 'called' : 'wrong receiver') }
    },
    get projectProgramTools() { return () => log.push('unexpected') },
  }
  let error: unknown
  try { nextSessionCommand(packet as never, port as never) } catch (caught) { error = caught }
  expect(error).toBe(failure)
  expect(log).toEqual(['read timers', 'timers', 'called', 'slots'])
})

it('looks up parse and the termination method before serializing the lifecycle input', () => {
  const log: string[] = []
  const endLifecycle = Object.defineProperty(() => 'null', 'call', {
    get() { log.push('call'); return Function.prototype.call },
  })
  const engine = { endLifecycle, finishLifecycle: () => '[]' }
  const registration = { close() {}, metadata: [{}] }
  const parse = Object.getOwnPropertyDescriptor(JSON, 'parse')!
  const stringify = Object.getOwnPropertyDescriptor(JSON, 'stringify')!
  try {
    Object.defineProperty(JSON, 'parse', { configurable: true, get() { log.push('parse'); return parse.value } })
    Object.defineProperty(JSON, 'stringify', {
      configurable: true, get() { log.push('stringify'); return stringify.value },
    })
    endLifecycleEffect(engine, registration as never, 'close')
  } finally {
    Object.defineProperty(JSON, 'parse', parse)
    Object.defineProperty(JSON, 'stringify', stringify)
  }
  expect(log).toEqual(['parse', 'call', 'stringify'])
})
