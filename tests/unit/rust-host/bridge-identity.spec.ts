import { expect, it, vi } from 'vitest'
import { installProviderHttpBridge } from '../../../packages/core/src/internal/rust-host/provider-http.ts'
import * as runtime from '../../../packages/core/src/internal/rust-runtime/index.ts'

function selections() {
  const owner = {}
  const bridge = () => Reflect.get(owner, Symbol.for('@alvin0/ai-agent-sdk/provider-http-bridge')) as unknown
  const current = runtime.getProviderSelection()
  if (!current) throw new Error('Expected an installed core runtime')
  // Exercise the extension bindings and verify publication to the selection slot.
  const factory = vi.fn((method: string, args: readonly unknown[]) => current.binding.coreJsGlue(method, args))
  const make = () => ({
    backend: current.backend,
    runProfiles: current.runProfiles,
    binding: { ...current.binding, coreJsGlue: factory },
    providerBridge: undefined as unknown,
  })
  const a = make()
  const b = make()
  const missing = make()
  Object.defineProperty(missing.binding, 'providerHttp', { value: undefined })
  return { owner, bridge, factory, a, b, missing }
}

it('binds each core host bridge once per live runtime, including after a runtime switch', () => {
  const { owner, bridge, factory, a, b, missing } = selections()
  const selected = vi.spyOn(runtime, 'getProviderSelection').mockReturnValue(undefined)
  try {
    installProviderHttpBridge(owner)
    expect(bridge()).toBeUndefined()
    selected.mockReturnValue(missing)
    expect(bridge()).toBeUndefined()
    expect(factory).not.toHaveBeenCalled()
    selected.mockReturnValue(a)
    const first = bridge()
    expect(first).toBeDefined()
    expect(a.providerBridge).toBe(first)
    for (let i = 0; i < 128; i++) expect(bridge()).toBe(first)
    expect(factory).toHaveBeenCalledTimes(1)
    selected.mockReturnValue(b)
    const second = bridge()
    expect(second).toBeDefined()
    expect(second).not.toBe(first)
    expect(b.providerBridge).toBe(second)
    selected.mockReturnValue(a)
    expect(bridge()).toBe(first)
    expect(factory).toHaveBeenCalledTimes(2)
    for (const [index, selection] of [a, b].entries()) {
      const [method, args] = factory.mock.calls[index]!
      expect(method).toBe('providerHttpExtensions')
      expect(args[0]).toBe(selection)
    }
  } finally {
    selected.mockRestore()
  }
})
