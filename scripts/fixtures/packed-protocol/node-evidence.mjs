import assert from 'node:assert/strict'

const savedBuffer = globalThis.Buffer
const savedProcess = globalThis.process
const savedFinalizationRegistry = globalThis.FinalizationRegistry
const loadedWithoutFinalizers = savedProcess.argv.includes('--without-finalizers')
let evidence
try {
  if (loadedWithoutFinalizers) globalThis.FinalizationRegistry = undefined
  const { runProtocolEvidence } = await import('./evidence.mjs')
  globalThis.Buffer = undefined
  globalThis.process = undefined
  evidence = await runProtocolEvidence()
  if (loadedWithoutFinalizers) {
    globalThis.FinalizationRegistry = savedFinalizationRegistry
    assert.deepEqual(await runProtocolEvidence(), evidence)
  } else if (evidence.wireBackend === 'wasm') {
    globalThis.FinalizationRegistry = undefined
    assert.deepEqual(await runProtocolEvidence(), evidence)
  }
} finally {
  globalThis.Buffer = savedBuffer
  globalThis.process = savedProcess
  globalThis.FinalizationRegistry = savedFinalizationRegistry
}
console.log(JSON.stringify(evidence))
