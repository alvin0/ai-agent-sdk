import { resolveSandboxPolicy, writableRoots } from '@alvin0/ai-agent-sdk-sandbox'
import * as mcpRegistry from './mcp-binding.mjs'
import { runPackedMcpFixture } from './mcp-smoke.mjs'
import * as sandboxRegistry from './sandbox-binding.mjs'

async function observe(registry, binding, method, exercise) {
  if (registry.rustRuntimeBackend() !== 'wasm' || typeof binding?.[method] !== 'function') {
    throw new Error(`Worker did not load the WASM implementation of ${method}`)
  }
  let calls = 0
  const witness = {
    ...binding,
    [method](...args) {
      calls++
      return Reflect.apply(binding[method], binding, args)
    },
  }
  registry.installRustRuntime('wasm', witness, typeof FinalizationRegistry === 'function')
  try {
    await exercise()
    if (calls === 0) throw new Error(`Worker did not call ${method}`)
    return calls
  } finally {
    registry.installRustRuntime('wasm', binding, typeof FinalizationRegistry === 'function')
  }
}

async function exerciseMcp() {
  const result = await runPackedMcpFixture()
  if (!(result.ready && result.listed && result.called && result.sum === 42 && result.aborted
    && result.authFailed && result.authObserved && result.boundedFailure
    && result.buffer === 'undefined' && result.process === 'undefined')) {
    throw new Error(`Worker MCP fixture failed: ${JSON.stringify(result)}`)
  }
}

function exerciseSandbox() {
  const policy = resolveSandboxPolicy({ cwd: '/repo' }, {
    mode: 'workspace-write', workspaceRoot: '/fallback', entries: [{ path: '/repo/build', access: 'write' }],
  })
  const grants = writableRoots(policy)
  if (policy.mode !== 'workspace-write' || policy.workspaceRoot !== '/repo'
    || grants.roots.length !== 1 || grants.roots[0] !== '/repo' || !grants.denied.includes('/repo/.git')) {
    throw new Error(`Unexpected Worker sandbox grants: ${JSON.stringify(grants)}`)
  }
}

export async function runCompanions() {
  const mcp = await observe(mcpRegistry, mcpRegistry.getMcpRuntime(), 'mcpCatalogPlan', exerciseMcp)
  const sandbox = await observe(sandboxRegistry, sandboxRegistry.getSandboxRuntime(), 'sandboxGrantPlan', exerciseSandbox)
  return { mcp, sandbox }
}
