import '@alvin0/ai-agent-sdk-core'
import { runPackedProtocolFixture } from './fixture.mjs'
import * as codec from './wire-binding.mjs'
import * as core from './core-binding.mjs'
import { driver, method } from './probe-config.mjs'

export async function runProtocolEvidence() {
  const backend = {
    wireBackend: codec.rustRuntimeBackend?.() ?? 'typescript',
    coreBackend: core.rustRuntimeBackend?.() ?? 'typescript',
  }
  const binding = codec.getWireRuntime?.()
  if (binding === undefined) return { ...await runPackedProtocolFixture(), ...backend, wireCalls: 0 }
  const { result, calls } = await countBindingCalls(binding, driver, method, runPackedProtocolFixture)
  return { ...result, ...backend, wireCalls: calls }
}

export async function countBindingCalls(binding, driver, method, operation) {
  const prototype = binding[driver]?.prototype
  const descriptor = prototype && Object.getOwnPropertyDescriptor(prototype, method)
  const call = descriptor?.value
  if (typeof call !== 'function') throw new Error(`Packed Rust binding lacks ${driver}.${method}`)
  let calls = 0
  Object.defineProperty(prototype, method, { ...descriptor, value(...args) {
    calls++
    return Reflect.apply(call, this, args)
  } })
  try {
    return { result: await operation(), calls }
  } finally {
    Object.defineProperty(prototype, method, descriptor)
  }
}
