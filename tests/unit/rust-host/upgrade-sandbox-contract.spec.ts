import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  accessInLayers, approveSandboxEscalation, breachedLimit, classifyExec, confiningPolicy, grantLayers,
  isSandboxApprovalSpent, resolveSandboxPolicy, unreadablePaths, writableRoots,
  type SandboxApproval, type SandboxExecutionPolicy, type SandboxPolicyRequest,
} from '@alvin0/ai-agent-sdk-sandbox'
import { isSafeBubblewrapVersion, platformChain } from '@alvin0/ai-agent-sdk-sandbox-node'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'sandbox_contract.json')

const deployment = {
  workspaceRoot: '/work/./project', mode: 'workspace-write', network: 'loopback',
  entries: [{ path: '/work/project/private', access: 'deny' }, { path: '/tmp/staging', access: 'write' }],
} as const

function inspect(policy: SandboxExecutionPolicy) {
  const confined = confiningPolicy(policy)
  if (!confined) return { policy }
  const layers = grantLayers(confined)
  const paths = ['/work/project/src', '/work/project/.git/config', '/work/project/private', '/tmp/staging', '/other']
  const access = paths.map(path => accessInLayers(path, layers))
  return { policy, layers, access, writable: writableRoots(confined), unreadable: unreadablePaths(confined) }
}

function resolve(request: SandboxPolicyRequest) {
  try { return inspect(resolveSandboxPolicy(request, deployment)) } catch (error) {
    if (!(error instanceof Error)) throw error
    return { error: error.message }
  }
}

function exercise(approval: SandboxApproval) {
  const first = resolve({ approval })
  const spent = isSandboxApprovalSpent(approval)
  const next = resolve({ approval })
  return { first, spent, next }
}

it('compares policy resolution, grant consumption, restrictions, runner chains and command classification', () => {
  const cases = [
    resolve({}), resolve({ mode: 'read-only', network: 'deny', sessionId: 't' }),
    resolve({ mode: 'danger-full-access' }), resolve({ network: 'allow-all' }), resolve({ cwd: 'relative' }),
    resolve({ entries: [{ path: '/work/project/src', access: 'read' }] }),
    resolve({ entries: [{ path: '/work/project/src', access: 'write' }] }),
  ]
  const tokens = [
    exercise(approveSandboxEscalation({ mode: 'danger-full-access', network: 'allow-all' })),
    exercise(approveSandboxEscalation({ entries: [{ path: '/work/project/private/data', access: 'read' }],
      scope: 'session', network: 'deny' })),
    exercise(approveSandboxEscalation({ mode: 'workspace-write', expiresAt: 1 })),
  ]
  const chains = ['linux', 'darwin', 'win32', 'other'].map(platformChain)
  const versions = ['bubblewrap 0.11.9', 'bubblewrap 0.12.0', 'not a version'].map(isSafeBubblewrapVersion)
  const commands = [['pwd'], ['git', 'status'], ['mkdir', 'build'], ['fixture-tool', 'arg']].map(args =>
    classifyExec(args))
  const usage = { wallClockMs: 8, peakMemoryBytes: 15, peakProcesses: 2, cpuMs: 4 }
  const breaches = [{ wallClockMs: 2, processes: 1 }, { memoryBytes: 12 }, { cpuMs: 6 }, { processes: 1 }].map(
    limits => breachedLimit(usage, limits) ?? null,
  )
  const report = { cases, tokens, chains, versions, commands, breaches }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
