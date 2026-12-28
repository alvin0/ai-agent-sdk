import assert from 'node:assert/strict'
import { Worker, isMainThread } from 'node:worker_threads'
import { createTraceId } from '@alvin0/ai-agent-sdk-core'
import { rustRuntimeBackend } from './node_modules/@alvin0/ai-agent-sdk-core/dist/internal/rust-runtime/index.js'

assert.match(createTraceId(), /^[0-9a-f]{32}$/)
if (isMainThread) {
  await Promise.all(Array.from({ length: 3 }, () => new Promise((resolve, reject) => {
    const worker = new Worker(new URL(import.meta.url))
    worker.once('error', reject)
    worker.once('exit', code => code === 0 ? resolve() : reject(new Error(`Worker exited with ${code}`)))
  })))
} else {
  assert.equal(rustRuntimeBackend(), 'wasm')
}
