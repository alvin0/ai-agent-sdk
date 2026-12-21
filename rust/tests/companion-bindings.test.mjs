import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import test from 'node:test'
import { pathToFileURL } from 'node:url'
import { runtimePackage } from '../../scripts/rust-build/common.mts'
import { companionExports } from './companion-exports.mjs'

const nativeFile = process.env.SDK_RUST_BINDINGS_NATIVE ?? process.argv[2]
const target = process.env.SDK_RUST_COMPANION_TARGET ?? process.argv[3]
assert(nativeFile && target, 'Expected native addon path and Rust WASM target directory')
const native = createRequire(import.meta.url)(resolve(nativeFile))
const setupExports = new Set(['default', 'initSync'])

function checkA2A({ A2AStream }) {
  const stream = new A2AStream(2, 10)
  try {
    assert.equal(stream.event(10), 0)
    stream.reduce(JSON.stringify({ payload: { $case: 'task', value: { id: 'task-1', contextId: 'context-1' } } }))
    const result = JSON.parse(stream.finish())
    assert.equal(result.kind, 'task')
    assert.equal(result.taskId, 'task-1')
    assert.equal(result.contextId, 'context-1')
    assert.equal(stream.event(1), 2)
    assert.equal(stream.event(1), 1)
  } finally {
    stream.free?.()
  }
}

function checkMcp(binding) {
  assert.deepEqual(binding.mcpCatalogPlan(Uint32Array.of(1, 1, 2, 3, 3, 2, 4, 2)), Uint32Array.of(1, 3))
  assert.deepEqual(binding.mcpCatalogPlan(Uint32Array.of(0xffff_ffff, 1, 2, 3, 2, 1)), Uint32Array.of(0, 2))
  assert.throws(() => binding.mcpCatalogPlan(Uint32Array.of(1, 1, 2)))
  const policy = new binding.McpPolicy(true, 2, 8, 2)
  try {
    const first = policy.setGeneration(true)
    assert.equal(policy.acceptsGeneration(first), true)
    assert.equal(policy.planReconnect(false, 0), 2)
    const second = policy.setGeneration(true)
    assert.equal(policy.acceptsGeneration(first), false)
    assert.equal(policy.acceptsGeneration(second), true)
    assert.equal(policy.planReconnect(true, 0), -1)
    assert.equal(policy.planReconnect(false, 0), 4)
    policy.markConnected(10)
    assert.equal(policy.reconnectNeedsTime(false), true)
    assert.equal(policy.planReconnect(false, 18), 2)
    assert.equal(policy.reconnectAttempts, 1)
    policy.close()
    assert.equal(policy.acceptsGeneration(second), false)
    assert.equal(policy.planReconnect(false, 30), -1)
  } finally {
    policy.free?.()
  }
}

function checkSandbox(binding) {
  const compare = pair => {
    const [left, right] = JSON.parse(pair)
    return left.localeCompare(right)
  }
  const call = (op, ...args) => JSON.parse(binding.sandboxCall(op, JSON.stringify(args), compare))
  assert.equal(binding.sandboxPolicyIndex('/root', 0), 1)
  assert.equal(binding.sandboxPolicyIndex('/root/..', 0), 0)
  assert.deepEqual(call('grantLayers', { mode: 'workspace-write', workspaceRoot: '/a' }, { protectSubpaths: false }),
    { value: [{ path: '/a', access: 'write', origin: 'mode' }] })
  assert.deepEqual(call('narrowNetwork', 'allow-all', 'deny'), { value: 'deny' })
  assert.deepEqual(call('narrowNetwork', 'deny', 'allow-all'), { value: 'deny' })
  assert.match(JSON.parse(binding.sandboxCall('grantLayers', 'malformed', compare)).error, /expected value/)
  const reads = []
  assert.equal(binding.sandboxResources(false, selector => {
    reads.push(selector)
    return [6, 7].includes(selector) ? 1 : 0
  }), 3)
  assert.deepEqual(reads, [0, 3, 6, 7, 8])
  const failure = { message: 'resource access failed' }
  assert.throws(() => binding.sandboxResources(false, () => { throw failure }), error => error === failure)
  assert.throws(() => binding.sandboxCall('dedupeRoots', '[["/a","/b"]]', () => { throw failure }),
    error => error === failure)
}

const checks = { a2a: checkA2A, mcp: checkMcp, sandbox: checkSandbox }
for (const [domain, check] of Object.entries(checks)) {
  test(`${domain} WASM exports only its domain and matches Native behavior`, async () => {
    assert.equal(native.nativeSdkAbi(domain), runtimePackage(domain).nativeAbi)
    const directory = resolve(target, `sdk-wasm-${domain}`)
    const wasm = await import(pathToFileURL(resolve(directory, 'sdk.js')).href)
    const bytes = await readFile(resolve(directory, 'sdk_bg.wasm'))
    wasm.initSync({ module: new WebAssembly.Module(bytes) })
    const names = Object.keys(wasm).filter(name => !setupExports.has(name)).sort()
    assert.deepEqual(names, [...companionExports[domain]].sort())
    check(native)
    check(wasm)
  })
}

test('Native addon ABI markers distinguish the SDK core from companion views', () => {
  assert.equal(native.nativeSdkAbi('core'), runtimePackage('core').nativeAbi)
  assert.equal(native.nativeSdkAbi('a2a'), runtimePackage('a2a').nativeAbi)
  assert.equal(native.nativeSdkAbi('mcp'), runtimePackage('mcp').nativeAbi)
  assert.equal(native.nativeSdkAbi('protocol-openai-chat-completions'), runtimePackage('protocol-openai-chat-completions').nativeAbi)
  assert.equal(native.nativeSdkAbi('unknown'), 0)
})
