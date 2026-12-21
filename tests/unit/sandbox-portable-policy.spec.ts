import { describe, expect, it } from 'vitest'
import {
  accessInLayers, approveSandboxEscalation, breachedLimit, confiningPolicy, grantLayers,
  isSandboxApprovalSpent, narrowNetwork, narrowPolicy, resolveSandboxPolicy, SandboxPolicyError,
  unreadablePaths, writableRoots,
} from '@alvin0/ai-agent-sdk-sandbox'
import type {
  FileSystemEntry, NetworkMode, ResourceLimits, SandboxPolicy, SandboxPolicyDefaults,
} from '@alvin0/ai-agent-sdk-sandbox'

const defaults: SandboxPolicyDefaults = { mode: 'read-only', workspaceRoot: '/repo', network: 'deny' }

describe('standalone sandbox portable policy', () => {
  it('rechecks changed restrictions and evaluates each workspace independently', () => {
    const entries: FileSystemEntry[] = [{ path: '/repo/a/../b', access: 'read' }]
    const first = resolveSandboxPolicy({ entries }, defaults)
    const second = resolveSandboxPolicy({ entries, cwd: '/changed' }, defaults)
    expect(second.workspaceRoot).toBe('/changed')
    expect(second.restrictions).toEqual([{ path: '/repo/b', access: 'read' }])
    expect(Object.isFrozen(second.restrictions)).toBe(true)
    entries[0] = { path: '/repo/a', access: 'deny' }
    expect(resolveSandboxPolicy({ entries }, defaults).restrictions).toEqual(entries)
    expect(first.restrictions).toEqual(second.restrictions)
    entries[0] = { path: '/repo/a', access: 'write' }
    expect(() => resolveSandboxPolicy({ entries }, defaults)).toThrow('may not grant write access')
  })

  it('narrows public request authority independently of file grants and authenticates approval capabilities', () => {
    const raised = { mode: 'danger-full-access', network: 'allow-all' } as const
    const resolved = resolveSandboxPolicy(raised, defaults)
    expect(resolved).toEqual({ mode: 'read-only', workspaceRoot: '/repo', network: 'deny' })
    expect(narrowPolicy(resolved, 'workspace-write')).toBe(resolved)
    expect(narrowNetwork('allow-all', 'loopback')).toBe('loopback')
    const minted = approveSandboxEscalation({ mode: 'workspace-write', network: 'loopback' })
    expect(() => resolveSandboxPolicy({ approval: { ...minted } }, defaults)).toThrow(SandboxPolicyError)
    expect(isSandboxApprovalSpent(minted)).toBe(false)
    expect(resolveSandboxPolicy({ ...raised, approval: minted }, defaults)).toMatchObject({
      mode: 'workspace-write', network: 'loopback',
    })
    expect(isSandboxApprovalSpent(minted)).toBe(true)
    expect(() => resolveSandboxPolicy({ approval: minted }, defaults)).toThrow('already used')
  })

  it('preserves approval consumption and validation when requests fail before producing any grants', () => {
    const minted = approveSandboxEscalation({ mode: 'workspace-write' })
    expect(() => resolveSandboxPolicy({
      approval: minted,
      entries: [{ path: '/repo/a', access: 'write' }],
    }, defaults)).toThrow('may not grant write access')
    expect(isSandboxApprovalSpent(minted)).toBe(true)
    expect(() => resolveSandboxPolicy({ network: 'invalid' as NetworkMode }, defaults))
      .toThrow("Unknown network mode 'invalid'")
    const approved = approveSandboxEscalation({ network: 'loopback', scope: 'session' })
    expect(resolveSandboxPolicy({ network: 'invalid' as NetworkMode, approval: approved }, defaults).network)
      .toBe('loopback')
    expect(isSandboxApprovalSpent(approved)).toBe(false)
  })

  it('intersects a broad restriction with nested standing grants and reapplies approved reopenings', () => {
    const approved = approveSandboxEscalation({
      entries: [{ path: '/repo/private/docs/review', access: 'write' }],
    })
    const policy = confiningPolicy(resolveSandboxPolicy({
      sessionMode: 'workspace-write', approval: approved,
      entries: [{ path: '/repo/private', access: 'deny' }, { path: '/scratch', access: 'read' }],
    }, {
      ...defaults, baseline: 'deny',
      entries: [{ path: '/repo/private', access: 'read' }, { path: '/repo/private/docs', access: 'write' }],
    }))!
    const options = { protectSubpaths: false, tempRoots: ['/scratch'], deniedPaths: ['/repo/private'] }
    const layers = grantLayers(policy, options)
    expect(layers).toEqual([
      { path: '/repo', access: 'write', origin: 'restriction' },
      { path: '/scratch', access: 'read', origin: 'restriction' },
      { path: '/repo/private', access: 'deny', origin: 'restriction' },
      { path: '/repo/private/docs/review', access: 'write', origin: 'approval' },
    ])
    expect(writableRoots(policy, options)).toEqual({
      roots: ['/repo', '/repo/private/docs/review'], denied: ['/scratch', '/repo/private'],
    })
    expect(unreadablePaths(policy, options)).toEqual(['/repo/private'])
    expect(accessInLayers('/repo/private/docs/file', layers, 'deny')).toBe('deny')
    expect(accessInLayers('/repo/private/docs/review/file', layers, 'deny')).toBe('write')
    expect(Object.isFrozen(layers) && layers.every(Object.isFrozen)).toBe(true)
  })

  it('preserves exact display spelling, host containment and equal-locale stable order', () => {
    const policy: SandboxPolicy = {
      mode: 'workspace-write', workspaceRoot: 'C:/Repo',
      entries: [
        { path: 'c:/REPO/docs', access: 'write' },
        { path: '/é', access: 'deny' },
        { path: '/e\u0301', access: 'deny' },
        { path: '/\ud800', access: 'deny' },
      ],
      restrictions: [{ path: 'c:/repo/docs', access: 'read' }],
      approvedEntries: [{ path: 'C:/REPO/docs/visible', access: 'write' }],
    }
    const layers = grantLayers(policy, { protectSubpaths: false })
    expect(layers.filter(layer => layer.path === '/é' || layer.path === '/e\u0301').map(layer => layer.path))
      .toEqual(['/é', '/e\u0301'])
    expect(layers.some(layer => layer.path === '/\ud800')).toBe(true)
    expect(accessInLayers('c:/repo/docs/file', layers)).toBe('read')
    expect(accessInLayers('c:/repo/DOCS/VISIBLE/file', layers)).toBe('write')
  })

  it('preserves each normalization boundary for UNC paths when restrictions are present', () => {
    const root = '\\\\machine\\share\\Root'
    const path = root + '\\Private'
    const layers = grantLayers({
      mode: 'workspace-write', workspaceRoot: root,
      entries: [{ path, access: 'read' }], restrictions: [{ path, access: 'deny' }],
      approvedEntries: [{ path: path + '\\allowed', access: 'write' }],
    }, { protectSubpaths: false })
    expect(layers).toEqual([
      { path: '/machine/share/Root', access: 'write', origin: 'restriction' },
      { path: '/machine/share/Root/Private', access: 'deny', origin: 'restriction' },
      { path: '//machine/share/Root/Private/allowed', access: 'write', origin: 'approval' },
    ])
  })

  it('resolves more than 1,024 layers through the portable grant planner', () => {
    const entries: FileSystemEntry[] = Array.from({ length: 1_025 }, (_, index) => ({
      path: `/repo/folder-${String(index).padStart(4, '0')}`, access: 'write',
    }))
    expect(writableRoots({ mode: 'read-only', workspaceRoot: '/repo', entries }).roots)
      .toEqual(entries.map(entry => entry.path))
  })

  it('checks resource breach priority lazily and preserves host exceptions', () => {
    const reads: string[] = []
    const usage = { peakMemoryBytes: 100, peakProcesses: 10, cpuMs: 100, wallClockMs: 100 }
    const limits: ResourceLimits = {
      get wallClockMs() { reads.push('wall'); return 100 },
      get processes() { reads.push('processes'); return 9 },
      get memoryBytes(): never { throw new Error('memory must not be read after a process breach') },
    }
    expect(breachedLimit(usage, limits)).toBe('processes')
    expect(reads).toEqual(['wall', 'wall', 'processes', 'processes'])
    const original = Error('host limit unavailable')
    const failure = { get wallClockMs(): never { throw original } }
    let thrown: unknown
    try { breachedLimit(usage, failure) } catch (error) { thrown = error }
    expect(thrown).toBe(original)
  })
})


it('invalidates compiled scalar choices and never reuses them for capabilities or entry lists', () => {
  const deployment = { workspaceRoot: '/first', mode: 'workspace-write' as const, network: 'allow-all' as NetworkMode }
  const first = resolveSandboxPolicy({ mode: 'read-only' }, deployment)
  expect(Object.isFrozen(first)).toBe(true)
  deployment.workspaceRoot = '/next'
  deployment.network = 'deny'
  expect(resolveSandboxPolicy({ mode: 'read-only' }, deployment)).toEqual({
    workspaceRoot: '/next', mode: 'read-only', network: 'deny',
  })
  expect(first.workspaceRoot).toBe('/first')
  expect(() => resolveSandboxPolicy({ mode: 'bogus' as never }, deployment)).toThrow(SandboxPolicyError)
  expect(() => resolveSandboxPolicy({ network: 'bogus' as never }, deployment)).toThrow(SandboxPolicyError)
  expect(() => resolveSandboxPolicy({ entries: [{ path: '/next', access: 'write' }] }, deployment)).toThrow()
})

it('keeps normalized session roots separate from scalar choices and mutable restrictions', () => {
  const entries: FileSystemEntry[] = [{ path: '/repo/private', access: 'deny' }]
  const defaults = { workspaceRoot: 'unused-relative', mode: 'workspace-write' as const, network: 'allow-all' as NetworkMode }
  const resolve = (cwd: string) => resolveSandboxPolicy({ cwd, entries }, defaults)
  for (const cwd of ['/repo/A/.', '/repo/B/.', '/repo/A/.', '/repo/B/.']) {
    expect(resolve(cwd).workspaceRoot).toBe(cwd.slice(0, -2))
  }
  defaults.network = 'deny'
  expect(resolve('/repo/A/.').network).toBe('deny')
  expect(() => resolve('relative')).toThrow(SandboxPolicyError)
  entries[0] = { path: '/repo/private', access: 'write' }
  expect(() => resolve('/repo/A/.')).toThrow(SandboxPolicyError)
})

it('captures current scalar properties on every call, including inherited values and accessors', () => {
  const defaults = { workspaceRoot: '/first', mode: 'workspace-write' as const }
  const entry = { path: '/first/a', access: 'read' as const }
  const entries = Object.freeze([entry])
  const resolve = () => resolveSandboxPolicy({ entries }, defaults)
  expect(resolve().restrictions?.[0]?.path).toBe('/first/a')
  entry.path = '/first/b'
  expect(resolve().restrictions?.[0]?.path).toBe('/first/b')
  Object.defineProperty(entry, 'path', { get: () => '/first/c' })
  expect(resolve().restrictions?.[0]?.path).toBe('/first/c')
  Object.setPrototypeOf(entry, { toJSON() { throw Error('unused serialization hook') } })
  expect(resolve().restrictions?.[0]?.path).toBe('/first/c')
  const scalar = () => resolveSandboxPolicy({}, defaults)
  scalar()
  scalar()
  Object.defineProperty(defaults, 'workspaceRoot', { get: () => '/next' })
  expect(scalar().workspaceRoot).toBe('/next')
  Reflect.deleteProperty(defaults, 'workspaceRoot')
  Object.setPrototypeOf(defaults, { workspaceRoot: '/inherited' })
  expect(scalar().workspaceRoot).toBe('/inherited')
  expect(resolveSandboxPolicy({}, Object.freeze({ ...defaults, workspaceRoot: '/fresh' })).workspaceRoot).toBe('/fresh')
})

it('matches general resolution for fresh scalar deployments and every mode/network ceiling', () => {
  const modes = ['read-only', 'workspace-write', 'danger-full-access'] as const
  const networks = ['deny', 'loopback', 'allow-all'] as const
  for (const mode of modes) for (const network of [...networks, undefined]) {
    for (const ask of [...modes, undefined]) for (const reach of [...networks, undefined]) {
      const deployment = { mode, workspaceRoot: '/root/新', ...(network && { network }) }
      const input = { ...(ask && { mode: ask }), ...(reach && { network: reach }) }
      const resolved = resolveSandboxPolicy(input, deployment)
      expect(Object.isFrozen(resolved)).toBe(true)
      expect({ ...resolved, sessionId: 's' }).toEqual(resolveSandboxPolicy({ ...input, sessionId: 's' }, deployment))
    }
  }
})

it('collates only within each normalized path depth and preserves ties', () => {
  const entries: FileSystemEntry[] = ['/z/a', '/x/../ä', '/a', '/é', '/e\u0301', '/a/b', '/a', '/'].map((path, i) =>
    ({ path, access: i % 2 ? 'read' : 'deny' }))
  const primary = resolveSandboxPolicy({ entries }, defaults)
  const ordinary = resolveSandboxPolicy({ entries, sessionId: 's' }, defaults)
  expect({ ...primary, sessionId: 's' }).toEqual(ordinary)
  expect(primary.restrictions?.every(Object.isFrozen)).toBe(true)
})

it('sorts detached canonical restrictions without changing the input or the previous result', () => {
  const entry = { path: '/repo/z', access: 'read' as const }
  const entries = [entry, { path: '/repo/a', access: 'deny' as const }]
  const resolve = () => resolveSandboxPolicy({ entries, cwd: '/repo' }, defaults)
  const first = resolve()
  expect(first.restrictions).toEqual([entries[1], entries[0]])
  expect(first.restrictions?.[1]).not.toBe(entry)
  expect(first.restrictions?.every(Object.isFrozen)).toBe(true)
  expect(Object.isFrozen(first.restrictions)).toBe(true)
  expect(resolve().restrictions).toEqual(first.restrictions)
  entry.path = '/repo/0'
  expect(resolve().restrictions).toEqual(entries)
  expect(first.restrictions?.[1]?.path).toBe('/repo/z')
})
