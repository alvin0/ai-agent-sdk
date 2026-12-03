import coreProbe from './core-probe.mjs'
import { getRustRuntime } from './core-binding.mjs'
import { countBindingCalls, runProtocolEvidence as responses } from './protocol-responses/evidence.mjs'
import { runProtocolEvidence as chat } from './protocol-openai-chat-completions/evidence.mjs'
import { runProtocolEvidence as anthropic } from './protocol-anthropic-messages/evidence.mjs'
import { runProtocolEvidence as gemini } from './protocol-gemini-interactions/evidence.mjs'
import { runCompanions } from './companions.mjs'
import { httpStreamRoute } from './http-stream.mjs'

async function runCore() {
  return await (await coreProbe.fetch()).json()
}

async function runMatrix() {
  const binding = getRustRuntime()
  if (binding === undefined) throw new Error('Core did not install its WASM binding')
  const core = await countBindingCalls(binding, 'TurnDriver', 'advance', runCore)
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
