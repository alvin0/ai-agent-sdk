import { effectReceipt } from '../../../packages/core/src/internal/rust-host/run-effect-binding.ts'
import { effectCapabilities } from '../../../packages/core/src/internal/rust-host/run-effect-capabilities.ts'
import { expect, it, vi } from 'vitest'
import { admitEntry } from '../../../packages/core/src/internal/rust-host/run-program-capabilities.ts'
import { captureManaged } from '../../../packages/core/src/internal/rust-host/run-team-admission.ts'
import { prepareSources } from '../../../packages/core/src/internal/rust-host/run-callbacks.ts'
import { sessionHooks, turnHooks } from '../../../packages/core/src/internal/rust-host/run-hook-facts.ts'
import { entrySnapshot } from '../../../packages/core/src/internal/rust-host/entry-snapshot.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'
import { performLifecycleAdmission, type LifecycleAdmission } from '../../../packages/core/src/internal/rust-host/run-lifecycle-admission.ts'

it('preserves callback receivers, synchronous entry and the ordered public context', async () => {
  const received: unknown[] = []
  const hooks = {
    beforeStep(input: unknown) { expect(this).toBe(hooks); received.push(input); return { kind: 'proceed' } },
    onRequestError(input: unknown) { expect(this).toBe(hooks); received.push(input); return 'retry' },
    onTurnEnd(input: unknown) { expect(this).toBe(hooks); received.push(input) },
  }
  const direct = { hooks, inlineStream: true }
  const snapshot = { entries: [], version: 1 } as const
  const signal = AbortSignal.abort(new Error('finished'))
  const entered = vi.fn()
  const host = effectCapabilities({direct, entered, signal, loggerContext: () => ({}), failed(_id: number, reason: unknown) { throw reason }} as never)
  const start = host.perform({ kind: 'beforeStep', id: 2, turn: 1, step: 1, workStep: 1, messages: [], stage: 'forcedFinal' },
    { finalizing: true, snapshot })
  expect(entered).toHaveBeenCalledOnce()
  expect(received[0]).toMatchObject({ phase: 'forced-final', finalizing: true, signal })
  expect(Object.isFrozen(snapshot)).toBe(true)
  expect(await start).toEqual({ kind: 'stepDecision', id: 2, events: [], decision: { kind: 'proceed' } })
  const retry = host.perform({ kind: 'requestError', id: 3, step: 1, turn: 1, retries: 0, consecutiveFailures: 1, failure: {} as never },
    { snapshot })
  expect(Object.keys(received[1] as object)).toEqual(['turn','step','consecutiveFailures','retries','failure','snapshot','signal','emit'])
  expect(await retry).toEqual({ kind: 'retryDecision', id: 3, events: [], decision: 'retry' })
  const end = host.perform({ kind: 'terminalHook', id: 4, hook: 'onTurnEnd', canContinue: false },
    { snapshot, turnOutcome: {} as never })
  expect((received[2] as { signal: AbortSignal }).signal.aborted).toBe(false)
  expect(await end).toEqual({ kind: 'terminalDecision', id: 4, decision: null })
})

it('keeps parse and user validation failure distinct from a missing host capability', () => {
  const callback = vi.fn(() => { throw Error('rejected') })
  const host = { validateOutput: callback }
  const input = { kind: 'validateOutput', id: 1, text: 'invalid' } as const
  expect(effectReceipt<{ valid: boolean }>('callback', input, host).valid).toBe(false)
  expect(callback).not.toHaveBeenCalled()
  expect(effectReceipt<{ valid: boolean }>('callback', { ...input, text: '{}' }, host).valid).toBe(false)
  expect(callback).toHaveBeenCalledOnce()
  expect(() => effectReceipt<{ valid: boolean }>('callback', input, undefined)).toThrow('Missing output validator')
})

it('projects both stop variants without dropping false or leaking private worker fields', async () => {
  async function admissionPayload(request: LifecycleAdmission, identity: { conversationId: string }) {
    const handler = vi.fn((_input: Record<string, unknown>) => ({}))
    const registration = { callbacks: [{ handler }] } as unknown as Parameters<typeof performLifecycleAdmission>[0]
    await performLifecycleAdmission(registration, { request, ...identity }, new AbortController().signal)
    expect(handler).toHaveBeenCalledOnce()
    const { signal, hookEventName, ...payload } = handler.mock.calls[0]![0]
    expect(signal).toBeInstanceOf(AbortSignal)
    expect(hookEventName).toBe(request.wave.event)
    return payload
  }
  for (const stopHookActive of [false, true]) {
    const tail = { lastAssistantMessage: 'done', stopHookActive }
    const worker = { agentId: 'a', agentType: 'test', task: 'private' }
    const wave: LifecycleAdmission['wave'] = {
      event: 'Stop', handlers: [{ fields: [], id: 0, timeoutMs: 100, background: false, matchRegex: false }],
    }
    const identity = { conversationId: 'session' }
    expect(await admissionPayload({ wave, payload: { kind: 'stop', reason: 'end', ...tail } }, identity))
      .toStrictEqual({ ...identity, reason: 'end', ...tail })
    expect(await admissionPayload({ wave, payload: { kind: 'lifecycle', intent: { kind: 'subagentStop', worker, ...tail } } }, identity))
      .toStrictEqual({ ...identity, agentId: 'a', agentType: 'test', ...tail })
  }
})

it('captures turn hooks once while session and factory paths retain their separate contracts', () => {
  const reads: string[] = []
  const hooks = new Proxy({ checkpoint: undefined }, { get(_, key) { reads.push(String(key)); return undefined } })
  const opts = { hooks }
  const { value } = admitEntry(opts, 'Turn')
  expect(turnHooks(value as unknown as Parameters<typeof turnHooks>[0], true)).toMatchObject({
    callerSnapshot: true, beforeStep: false, checkpoint: false, onTurnEnd: false,
  })
  expect(reads.splice(0)).toEqual(['checkpoint'])
  sessionHooks({ options: opts } as unknown as Parameters<typeof sessionHooks>[0])
  expect(reads).toEqual(['afterToolBatch','beforeStep','beforeCompletion','onTerminalRecovery','onTurnEnd','checkpoint','onRequestError'])
  let captures = 0
  const invalid = { maxRetainedWorkers: 0, get workerFactory() { captures++; return undefined } }
  expect(() => captureManaged(invalid as unknown as Parameters<typeof captureManaged>[0])).toThrow('Invalid managed team configuration')
  expect(captures).toBe(1)
})

const guardLayout = { opaque: new Set<string>(), shallow: new Set(['runtimeLimits']), receivers: new Set<string>(),
  descriptors: new Set<PropertyKey>(), symbols: [], brands: [] }
function validRunGuards(runtimeLimits: object): boolean {
  const { packet } = entrySnapshot({ runtimeLimits }, 'support', guardLayout)
  return (JSON.parse(requireRustRuntime().admitSessionEntry(packet)) as { supported: boolean }).supported
}

it('checks warning thresholds, reserves and timer bounds at admission', () => {
  for (const limit of [-1, 0, 1, 2, 3, 8, 9, 2 ** 31 - 1, 2 ** 31, NaN]) {
    expect(validRunGuards({ repeatToolLimit: limit })).toBe(limit >= 3)
    const tool = () => admitEntry({ bounds: { maxToolDurationMs: limit } }, 'Turn')
    const reserve = () => admitEntry({ bounds: { maxTotalTokens: 3, finalReportReserveTokens: limit } }, 'Turn')
    if (limit >= 1 && limit < 2 ** 31) expect(tool).not.toThrow()
    else expect(tool).toThrow(TypeError)
    if (limit >= 0 && limit < 3) expect(reserve).not.toThrow()
    else expect(reserve).toThrow(TypeError)
  }
})

it('captures guard fields before validation without invoking foreign conversion methods', () => {
  const reads: string[] = []
  const options = new Proxy({ repeatToolLimit: { toJSON() { throw new Error('coerced') } } }, {
    get(value, key) { reads.push(String(key)); return Reflect.get(value, key) },
  })
  expect(validRunGuards(options as never)).toBe(false)
  expect(reads).toEqual(['repeatToolLimit'])
  expect(validRunGuards({ repeatToolLimit: 'auto' })).toBe(true)
  expect(validRunGuards({ toolCycleLimit: Infinity })).toBe(false)
  expect(validRunGuards({ toolCycleLimit: null as never })).toBe(false)
})

it('preserves aliases, method receivers and opaque handles during a graph capture', () => {
  const signal = new AbortController().signal
  const shared = { label: 'original' }
  const schema = { __proto__: null, a: shared, b: shared, self: undefined as unknown }
  schema.self = schema
  const hooks = { beforeStep() { return this } }
  const section = { id: 'probe', resolve() { return this } }
  const { value } = admitEntry({ signal, hooks, contextSections: [section], outputFormat: { schema } }, 'Turn')
  shared.label = 'changed'
  expect(value.signal).toBe(signal)
  expect(value.hooks.beforeStep()).toBe(hooks)
  expect(value.contextSections[0]?.resolve()).toBe(section)
  expect(value.outputFormat.schema.self).toBe(value.outputFormat.schema)
  expect(value.outputFormat.schema.a).toBe(value.outputFormat.schema.b)
  expect(value.outputFormat.schema.b.label).toBe('original')
})

it('keeps recovery and error rendering receipts distinct when the user throws', () => {
  const recovery = vi.fn(() => { throw new TypeError('recovery') })
  const render = vi.fn(() => { throw new Error('renderer') })
  const hooks = { onTerminalRecovery: recovery }
  const host = { hooks, renderToolError: render }
  const context = {} as never
  const failure = {} as never
  expect(effectReceipt('callback', { kind: 'terminalRecovery', id: 4, context }, host))
    .toStrictEqual({ kind: 'terminalRecovered', id: 4, formatted: null })
  expect(recovery.mock.contexts).toEqual([hooks])
  expect(recovery).toHaveBeenCalledWith(context)
  expect(effectReceipt('callback', { kind: 'renderToolError', id: 5, failure }, host))
    .toStrictEqual({ kind: 'toolErrorRendered', id: 5, text: undefined })
  expect(render).toHaveBeenCalledOnce()
  expect(Object.isFrozen(failure)).toBe(true)
})

it('keeps source receipt failures distinct from discovery rejections', async () => {
  const sentinel = new Error('receipt')
  const host = { discoverSkills: async () => undefined } as unknown as Parameters<typeof prepareSources>[1]
  const failed = vi.fn(() => { throw new Error('unexpected discovery failure') })
  const action = { kind: 'prepareToolSources', id: 1 } as Parameters<typeof prepareSources>[0]
  await expect(prepareSources(action, host, [], () => {}, () => { throw sentinel }, failed)).rejects.toBe(sentinel)
  expect(failed).not.toHaveBeenCalled()
})
