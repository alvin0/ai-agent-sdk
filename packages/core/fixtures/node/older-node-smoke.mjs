import assert from 'node:assert/strict'

// Simulate the API level exposed by Node 22.12 before loading the SDK.
Object.defineProperty(process.versions, 'napi', { value: '9' })
const { createTraceId } = await import('@alvin0/ai-agent-sdk-core')
const internals = './node_modules/@alvin0/ai-agent-sdk-core/dist/internal'
const { rustRuntimeBackend } = await import(internals + '/rust-runtime/index.js')
assert.match(createTraceId(), /^[0-9a-f]{32}$/)
assert.equal(rustRuntimeBackend(), 'wasm')
