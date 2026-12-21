import coreProbe from './core-probe.mjs'
import * as coreRegistry from './core-binding.mjs'
import { runProtocolEvidence as responses } from './protocol-responses/evidence.mjs'
import { runProtocolEvidence as chat } from './protocol-openai-chat-completions/evidence.mjs'
import { runProtocolEvidence as anthropic } from './protocol-anthropic-messages/evidence.mjs'
import { runProtocolEvidence as gemini } from './protocol-gemini-interactions/evidence.mjs'
import { runCompanions } from './companions.mjs'
import { httpStreamRoute } from './http-stream.mjs'
import { assertRunEngineEvidence } from './shared/run-engine-evidence.js'

async function runCore() {
  const binding = coreRegistry.getRustRuntime()
  if (coreRegistry.rustRuntimeBackend() !== 'wasm' || typeof binding?.runJsRustTask !== 'function') {
    throw new Error('Core did not install its WASM task executor')
  }
  let calls = 0
  const prototype = binding.RustTask.prototype
  const owned = Object.getOwnPropertyDescriptor(prototype, 'runOwned')
  if (typeof owned?.value === 'function') {
    Object.defineProperty(prototype, 'runOwned', { ...owned, value(...args) {
      calls++
      return Reflect.apply(owned.value, this, args)
    } })
  }
  coreRegistry.installRustRuntime('wasm', {
    ...binding,
    runJsRustTask(args) {
      calls++
      return binding.runJsRustTask(args)
    },
  }, binding.wasmFinalizersAvailable)
  try {
    const result = await (await coreProbe.fetch()).json()
    const engine = binding.AgentSessionEngine
    let sessions = 0
    coreRegistry.installRustRuntime('wasm', {
      ...binding,
      AgentSessionEngine: new Proxy(engine, {
        construct(target, args, receiver) {
          sessions++
          return Reflect.construct(target, args, receiver)
        },
      }),
    }, binding.wasmFinalizersAvailable)
    const sdk = await import('@alvin0/ai-agent-sdk-core')
    const agent = await import('@alvin0/ai-agent-sdk-core/agent')
    const runEngine = await assertRunEngineEvidence(sdk, agent)
    return { result, calls, runEngine, sessions }
  } finally {
    if (owned) Object.defineProperty(prototype, 'runOwned', owned)
    coreRegistry.installRustRuntime('wasm', binding, binding.wasmFinalizersAvailable)
  }
}

async function runMatrix() {
  const core = await runCore()
  const protocols = {}
  for (const probe of [responses, chat, anthropic, gemini]) {
    const evidence = await probe()
    protocols[evidence.protocol] = evidence
  }
  return { core, protocols, companions: await runCompanions() }
}

let matrix
export default {
  async fetch(request, _env, context) {
    const { pathname } = new URL(request.url)
    if (pathname.startsWith('/stream/')) return await httpStreamRoute(request, context, pathname)
    matrix ??= runMatrix()
    return Response.json(await matrix)
  },
}
