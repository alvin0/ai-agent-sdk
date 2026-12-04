import assert from 'node:assert/strict'
import metadata from '@alvin0/ai-agent-sdk-core/package.json' with { type: 'json' }
import * as sdk from '@alvin0/ai-agent-sdk-core'
import * as agent from '@alvin0/ai-agent-sdk-core/agent'
import * as skills from '@alvin0/ai-agent-sdk-core/skills'
import { logicReviewEvidence } from './shared/logic-review.js'
import { overflowEvidence } from './shared/overflow.js'
import { contextOptimizationEvidence } from './shared/context-optimization.js'
import { assertRuntimeContracts } from './shared/runtime-contracts.js'
import { assertSkillActivationPolicy } from './shared/skill-activation.js'
import { rustRuntimeBackend } from './node_modules/@alvin0/ai-agent-sdk-core/dist/internal/rust-runtime/index.js'

const { ModelAdapter, ModelRegistry, createAgentRuntime, SDK_VERSION, createTraceId } = sdk

class FixtureAdapter extends ModelAdapter {
  stream() {
    return (async function* () {
      yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 2 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    })()
  }
}

async function runSmoke() {
  assert.match(createTraceId(), /^[0-9a-f]{32}$/)
  assert.equal(SDK_VERSION, metadata.version)
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new FixtureAdapter())
  const call = registry.stream({ provider: 'fixture', model: 'model', messages: [] })
  for await (const _chunk of call) { /* drain */ }
  assert.deepEqual((await call.report).reported, { inputTokens: 1, outputTokens: 2, totalTokens: 3 })
  assert.equal((await overflowEvidence({ ModelAdapter, ModelRegistry })).settled, true)
  assert.equal((await logicReviewEvidence({ ModelAdapter, createAgentRuntime })).cancellation, true)
  assert.equal((await contextOptimizationEvidence({ ModelAdapter, createAgentRuntime })).packed, true)
  await assertRuntimeContracts(sdk, agent)
  await assertSkillActivationPolicy(skills)
  if (process.argv.includes('--require-native')) assert.equal(rustRuntimeBackend(), 'native')
  if (process.argv.includes('--require-wasm')) assert.equal(rustRuntimeBackend(), 'wasm')
  console.log('node:pass')
}

export const smoke = runSmoke()
smoke.catch(error => {
  console.error(error)
  process.exitCode = 1
})
