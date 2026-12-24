import { mkdtemp, realpath, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it, vi } from 'vitest'
import { normalizePath, type SandboxPolicy, type WritableRootOptions } from '@alvin0/ai-agent-sdk-sandbox'
import {
  seatbeltNetworkEnforcement, seatbeltProbeArgs, seatbeltProfileArgs,
} from '../../packages/sandbox-node/src/backends/seatbelt.ts'
import { sandboxGlue } from '../../packages/sandbox-node/src/internal/bridge.ts'
import recordings from '../fixtures/parity/sandbox-node/seatbelt-profile.json'

interface Recording {
  policy: SandboxPolicy & Required<Pick<SandboxPolicy, 'entries'>>
  options: WritableRootOptions
  aliases: readonly string[]
  expected: readonly string[]
  probe: readonly string[]
  network: string
}

it.skipIf(process.platform === 'win32').each(recordings as Recording[])(
  'replays the Seatbelt profile with $policy.network',
  async ({ policy, options, aliases, expected, probe, network }) => {
    const directory = await mkdtemp(join(tmpdir(), 'sdk-seatbelt-'))
    try {
      const root = normalizePath(await realpath(directory))
      const place = (path: string) => path.replaceAll('/fixture', root)
      const actual = await seatbeltProfileArgs({
        ...policy, workspaceRoot: root, entries: policy.entries.map(entry => ({ ...entry, path: place(entry.path) })),
      }, { ...options, deniedPaths: (options.deniedPaths ?? []).map(place) }, aliases.map(place))
      expect(actual).toEqual(expected.map(place))
      expect(Object.isFrozen(actual)).toBe(true)
      expect(seatbeltProbeArgs()).toEqual(probe)
      expect(seatbeltNetworkEnforcement(policy.network ?? 'allow-all')).toBe(network)
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
)

it('caches successful and unsuccessful validation with bounded FIFO eviction', () => {
  const spawnSync = vi.fn((_program: string, args: string[]) => ({ status: args[1] === 'reject' ? 1 : 0 }))
  const hooks = { spawnSync }
  const accept = (profile: string) => sandboxGlue('seatbeltAccepted', [profile], hooks)
  expect(accept('reject')).toBe(false)
  expect(accept('reject')).toBe(false)
  expect(accept('accept')).toBe(true)
  expect(accept('accept')).toBe(true)
  expect(spawnSync).toHaveBeenCalledTimes(2)
  for (let index = 0; index < 127; index++) accept(String(index))
  expect(accept('reject')).toBe(false)
  expect(spawnSync).toHaveBeenCalledTimes(130)
})
