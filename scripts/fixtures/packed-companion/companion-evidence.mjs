import { probe } from './companion-config.mjs'
import * as fixture from './companion-fixture.mjs'
import * as registry from './companion-runtime.mjs'

function validateFixture(result) {
  if (probe.slug === 'mcp'
    && (result.ready !== true || result.listed !== true || result.called !== true || result.sum !== 42)) {
    throw new Error(`Invalid public MCP fixture evidence: ${JSON.stringify(result)}`)
  }
}

function observeMethod(binding, count) {
  const descriptor = Object.getOwnPropertyDescriptor(binding, probe.method)
  const original = descriptor?.value
  if (typeof original !== 'function') throw new Error(`Missing Rust probe method ${probe.method}`)
  Object.defineProperty(binding, probe.method, { ...descriptor, value(...args) {
    count(args)
    return Reflect.apply(original, this, args)
  } })
  return () => Object.defineProperty(binding, probe.method, descriptor)
}

function observeWasmFunction(binding, count) {
  const original = binding[probe.method]
  if (typeof original !== 'function') throw new Error(`Missing WASM probe function ${probe.method}`)
  // ESM namespace exports are immutable. Wrap the already selected WASM binding.
  const finalizes = binding.wasmFinalizersAvailable === true
  const observed = { ...binding, [probe.method](...args) {
    count(args)
    return Reflect.apply(original, binding, args)
  } }
  registry.installRustRuntime('wasm', observed, finalizes)
  return () => registry.installRustRuntime('wasm', binding, finalizes)
}

export async function runCompanionEvidence(expected) {
  const backend = registry.rustRuntimeBackend() ?? 'typescript'
  if (backend !== expected) throw new Error(`${probe.slug} expected ${expected}, selected ${backend}`)
  if (backend === 'typescript') {
    validateFixture(await fixture[probe.run]())
    return { backend, calls: 0 }
  }
  const binding = registry[probe.getter]()
  if (!binding) throw new Error(`${probe.slug} did not load the ${backend} binding`)
  let calls = 0
  // Count actual admissions into the Rust reducer, not link creation or
  // unrelated uses of the shared bridge. Each Rust plan supplies its own
  // send function and passes the reducer's accept callback to the reader.
  const count = args => {
    if (probe.slug !== 'a2a') { calls++; return }
    const [operation, , hooks] = args
    if (operation !== 'init') return
    args[2] = { ...hooks, prepareStream(link, options, plan, fallback) {
      const send = plan.stream.send
      plan.stream.send = (drain, input) => send((params, accept, finish) =>
        drain(params, (...event) => { calls++; return accept(...event) }, finish), input)
      return hooks.prepareStream(link, options, plan, fallback)
    } }
  }
  const cleanup = backend === 'wasm'
    ? observeWasmFunction(binding, count) : observeMethod(binding, count)
  try {
    validateFixture(await fixture[probe.run]())
    if (calls === 0) throw new Error(`${probe.slug} public fixture did not call ${probe.method}`)
    return { backend, calls }
  } finally {
    cleanup()
  }
}
