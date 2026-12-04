import * as sdk from '@alvin0/ai-agent-sdk-core'
import * as agent from '@alvin0/ai-agent-sdk-core/agent'
import { rustRuntimeBackend } from '../../../core-binding.js'
import { assertBlockProjection } from '../../../shared/block-projection.js'
import { assertRuntimeContracts } from '../../../shared/runtime-contracts.js'

export const runtime = 'edge'

export async function GET() {
  assertBlockProjection(sdk)
  const host = globalThis.EdgeRuntime ?? 'nodejs'
  const abortSignalAny = typeof AbortSignal.any
  const backend = rustRuntimeBackend()
  try {
    const contracts = await assertRuntimeContracts(sdk, agent)
    return Response.json({ host, backend, abortSignalAny, contracts })
  } catch (error) {
    if (abortSignalAny !== 'undefined' || !(error instanceof TypeError)
      || !error.message.includes('AbortSignal.any is not a function')) throw error
    return Response.json({ host, backend, abortSignalAny, contracts: 'missing-abort-signal-any' })
  }
}
