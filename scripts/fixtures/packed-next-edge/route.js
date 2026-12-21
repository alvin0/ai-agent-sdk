import * as sdk from '@alvin0/ai-agent-sdk-core'
import * as agent from '@alvin0/ai-agent-sdk-core/agent'
import { getRustRuntime, installRustRuntime, rustRuntimeBackend } from '../../../core-binding.js'
import { assertBlockProjection } from '../../../shared/block-projection.js'
import { assertRuntimeContracts } from '../../../shared/runtime-contracts.js'
import { assertRunEngineEvidence } from '../../../shared/run-engine-evidence.js'

export const runtime = 'edge'

async function assertJavaScriptGlue(runtime) {
  const original = { code: 'fixture' }
  const record = runtime.providerHttpJsBridge('logRecord', [{ value: original, timestampMs: 0 }], {})
  if (record.value !== original || record.timestamp !== '1970-01-01T00:00:00.000Z') {
    throw new Error('The packed JavaScript provider bridge returned incorrect log evidence')
  }
  const task = runtime.callHost('fail', 'null')
  const host = { call() { throw original } }
  try {
    await runtime.runJsRustTask([task, host, {}, () => false])
  } catch (error) {
    if (error === original) return
    throw error
  }
  throw new Error('The packed JavaScript task executor lost the callback exception')
}

async function verifyRunEngine(backend, abortSignalAny) {
  if (backend !== 'wasm') {
    return abortSignalAny === 'function' ? await assertRunEngineEvidence(sdk, agent) : 'missing-abort-signal-any'
  }
  const binding = getRustRuntime()
  let sessions = 0
  const engine = new Proxy(binding.AgentSessionEngine, {
    construct(target, args, receiver) {
      sessions++
      return Reflect.construct(target, args, receiver)
    },
  })
  installRustRuntime('wasm', { ...binding, AgentSessionEngine: engine }, binding.wasmFinalizersAvailable)
  try {
    const result = await assertRunEngineEvidence(sdk, agent)
    if (sessions !== 1) throw new Error('Next Edge did not start the Rust session')
    return result
  } finally {
    installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
  }
}

export async function GET() {
  assertBlockProjection(sdk)
  const host = globalThis.EdgeRuntime ?? 'nodejs'
  const abortSignalAny = typeof AbortSignal.any
  const backend = rustRuntimeBackend()
  if (backend === 'wasm') await assertJavaScriptGlue(getRustRuntime())
  const runEngine = await verifyRunEngine(backend, abortSignalAny)
  try {
    const contracts = await assertRuntimeContracts(sdk, agent)
    return Response.json({ host, backend, abortSignalAny, contracts, runEngine })
  } catch (error) {
    // The owned turn can run with listener-based cancellation. The next
    // contract creates a platform, which explicitly checks this feature.
    if (abortSignalAny !== 'undefined') throw error
    if (backend === 'wasm') {
      if (!(error instanceof Error) || error.name !== 'UnsupportedRuntimeError'
        || error.code !== 'UNSUPPORTED_RUNTIME' || error.feature !== 'AbortSignal.any'
        || error.message !== 'Required Web Platform feature is unavailable: AbortSignal.any') throw error
    } else if (!(error instanceof TypeError) || !error.message.includes('AbortSignal.any is not a function')) {
      throw error
    }
    return Response.json({ host, backend, abortSignalAny, contracts: 'missing-abort-signal-any', runEngine })
  }
}
