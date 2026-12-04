import assert from 'node:assert/strict'
import { overflowEvidence } from './shared/overflow.js'
import { logicReviewEvidence } from './shared/logic-review.js'
import { contextOptimizationEvidence } from './shared/context-optimization.js'
import { assertBlockProjection } from './shared/block-projection.js'
import { rustRuntimeBackend } from './node_modules/@alvin0/ai-agent-sdk-core/dist/internal/rust-runtime/index.js'

const savedBuffer = globalThis.Buffer
const savedProcess = globalThis.process
const savedFinalizationRegistry = globalThis.FinalizationRegistry
const loadedWithoutFinalizers = savedProcess.argv.includes('--without-finalizers')
try {
  globalThis.Buffer = undefined
  globalThis.process = undefined
  if (loadedWithoutFinalizers) globalThis.FinalizationRegistry = undefined
  if (savedProcess.argv.includes('--require-web-entry')) {
    assert.match(import.meta.resolve('@alvin0/ai-agent-sdk-core'), /\/dist-web\/index\.js$/)
    assert.match(import.meta.resolve('@alvin0/ai-agent-sdk-core/agent'), /\/dist-web\/agent\.js$/)
  }
  const sdk = await import('@alvin0/ai-agent-sdk-core')
  const agent = await import('@alvin0/ai-agent-sdk-core/agent')
  const { assertRuntimeContracts } = await import('./shared/runtime-contracts.js')
  assert.equal(typeof globalThis.Buffer, 'undefined')
  assert.equal(typeof globalThis.process, 'undefined')
  assert.match(sdk.createTraceId(), /^[0-9a-f]{32}$/)
  assert.equal((await overflowEvidence(sdk)).settled, true)
  assert.equal((await logicReviewEvidence(sdk)).cancellation, true)
  assert.equal((await contextOptimizationEvidence(sdk)).packed, true)
  await assertRuntimeContracts(sdk, agent)
  if (savedProcess.argv.includes('--require-wasm')) assert.equal(rustRuntimeBackend(), 'wasm')
  if (rustRuntimeBackend() === 'wasm') {
    await assertAssemblerWithoutFinalizers(sdk, undefined)
    if (loadedWithoutFinalizers) await assertAssemblerWithoutFinalizers(sdk, savedFinalizationRegistry)
  }
  const span = sdk.createCoreSpan({
    name: 'sdk.model.call',
    runId: 'standards-run',
    startedAt: new Date().toISOString(),
    monotonicMs: 0,
  })
  assert.match(span.traceparent, /^00-[0-9a-f]{32}-[0-9a-f]{16}-01$/)
} finally {
  globalThis.Buffer = savedBuffer
  globalThis.process = savedProcess
  globalThis.FinalizationRegistry = savedFinalizationRegistry
}
console.log('standards:pass')

async function assertAssemblerWithoutFinalizers(sdk, registry) {
  const { BlockCloseLedger } = await import('./node_modules/@alvin0/ai-agent-sdk-core/dist-web/sdk.js')
  const savedFinalizationRegistry = globalThis.FinalizationRegistry
  const savedCommit = BlockCloseLedger.prototype.commit
  try {
    globalThis.FinalizationRegistry = registry
    BlockCloseLedger.prototype.commit = () => { throw new Error('unfinalizable WASM block ledger') }
    assertBlockProjection(sdk)
  } finally {
    BlockCloseLedger.prototype.commit = savedCommit
    globalThis.FinalizationRegistry = savedFinalizationRegistry
  }
}
