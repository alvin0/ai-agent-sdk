import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import * as sandbox from '@alvin0/ai-agent-sdk-sandbox'
import type { PathResolver, SandboxApprovalGrant, SandboxPolicy } from '@alvin0/ai-agent-sdk-sandbox'

function fixture<T>(name: string): T {
  return JSON.parse(readFileSync(new URL(`../fixtures/parity/sandbox/${name}.json`, import.meta.url), 'utf8')) as T
}

interface PortableCase {
  op: keyof typeof sandbox
  args: unknown[]
  result?: unknown
  error?: { name: string; code: string; message: string }
}

it.each(fixture<PortableCase[]>('portable'))('replays $op with $args', ({ op, args, result, error }) => {
  const operation = sandbox[op]
  if (typeof operation !== 'function') throw new Error(`Invalid fixture operation ${op}`)
  const run = () => Reflect.apply(operation, undefined, args) as unknown
  if (error !== undefined) expect(run).toThrow(expect.objectContaining(error))
  else expect(run() ?? null).toEqual(result)
})

interface ApprovalCase {
  grant: SandboxApprovalGrant
  times: number[]
  token: unknown
  results: { spent: boolean; error?: string }[]
}

it.each(fixture<ApprovalCase[]>('approval'))('replays approval consumption and expiry for $grant', test => {
  const token = sandbox.approveSandboxEscalation(test.grant)
  expect(token).toEqual(test.token)
  expect(sandbox.isSandboxApproval(token)).toBe(true)
  expect(sandbox.isSandboxApproval({ ...token })).toBe(false)
  const results = test.times.map(now => {
    try {
      expect(sandbox.requireSandboxApproval(token, now)).toBe(token)
      return { spent: sandbox.isSandboxApprovalSpent(token) }
    } catch (error) {
      expect(error).toBeInstanceOf(sandbox.SandboxPolicyError)
      return { spent: sandbox.isSandboxApprovalSpent(token), error: (error as Error).message }
    }
  })
  expect(results).toEqual(test.results)
})

const fence = fixture<{
  policy: SandboxPolicy
  files: Record<string, { real?: string; link?: string; count?: number }>
  cases: { op: 'isWritable' | 'isReadable' | 'isAliased'; path: string; result: boolean }[]
}>('fence')

it.each(fence.cases)('replays fence $op for $path', async ({ op, path, result }) => {
  const resolver: PathResolver = {
    exists: async name => Object.hasOwn(fence.files, name),
    realpath: async name => {
      const real = fence.files[name]?.real
      if (real === undefined) throw new Error(`Missing realpath for ${name}`)
      return real
    },
    readLink: async name => fence.files[name]?.link,
    hardLinkCount: async name => fence.files[name]?.count ?? 1,
  }
  await expect(sandbox.createFsFence(fence.policy, resolver)[op](path)).resolves.toBe(result)
})

it('retains the memoized layer resolution and the resolver rejection identity', async () => {
  const original = { fixture: 'realpath unavailable' }
  let reads = 0
  const resolver: PathResolver = {
    exists: async () => true,
    realpath: async name => {
      if (name !== '/work') return name
      reads++
      throw original
    },
  }
  const handle = sandbox.createFsFence(fence.policy, resolver, { protectSubpaths: false })
  await expect(handle.isReadable('/work/a')).rejects.toBe(original)
  await expect(handle.isWritable('/work/b')).rejects.toBe(original)
  expect(reads).toBe(1)
})
