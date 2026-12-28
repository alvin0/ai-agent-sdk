import assert from 'node:assert/strict'
import { register } from 'node:module'

// Model a bundler that parses the CommonJS shim as ESM without transforming it.
register(new URL('./esm-only-loader.mjs', import.meta.url))
const { createTraceId } = await import('@alvin0/ai-agent-sdk-core')
assert.match(createTraceId(), /^[0-9a-f]{32}$/)
