import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { normalizePath, type SandboxPolicy, type WritableRootOptions } from '@alvin0/ai-agent-sdk-sandbox'
import {
  bwrapNetworkEnforcement, bwrapProbeArgs, bwrapProfileArgs, type BwrapVariant,
} from '../../packages/sandbox-node/src/backends/bwrap.ts'
import { sandboxGlue } from '../../packages/sandbox-node/src/internal/bridge.ts'
import recordings from '../fixtures/parity/sandbox-node/bwrap-profile.json'

interface Recording {
  policy: SandboxPolicy & Required<Pick<SandboxPolicy, 'entries'>>
  options: WritableRootOptions & Required<Pick<WritableRootOptions, 'deniedPaths'>>
  aliases: readonly string[]
  variant: BwrapVariant
  expected: string[]
  probe: string[]
  network: string
}

it.skipIf(process.platform === 'win32').each(recordings as Recording[])(
  'replays the Bubblewrap $variant profile with $policy.network',
  async ({ policy, options, aliases, variant, expected, network, probe }) => {
    const directory = await mkdtemp(join(tmpdir(), 'sandbox-profile-'))
    try {
      const root = normalizePath(await realpath(directory))
      await mkdir(join(root, 'masked', 'nested'), { recursive: true })
      await writeFile(join(root, 'masked', 'nested', 'file'), '')
      await writeFile(join(root, 'alias'), '')
      const place = (path: string) => path.replace('/fixture', root)
      const actual = await bwrapProfileArgs({
        ...policy, workspaceRoot: root, entries: policy.entries.map(entry => ({ ...entry, path: place(entry.path) })),
      }, { ...options, deniedPaths: options.deniedPaths.map(place) }, variant, aliases.map(place))
      expect(actual).toEqual(expected.map(place))
      expect(Object.isFrozen(actual)).toBe(true)
      expect(bwrapProbeArgs('/fixture', variant)).toEqual(probe)
      expect(bwrapNetworkEnforcement(policy.network ?? 'allow-all')).toBe(network)
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
)

it('preserves a thrown policy value as an asynchronous profile rejection', async () => {
  const thrown = Symbol('policy getter failed')
  const policy: SandboxPolicy = {
    mode: 'read-only', workspaceRoot: '/fixture',
    get network(): never { throw thrown },
  }
  await expect(bwrapProfileArgs(policy, {})).rejects.toBe(thrown)
})

it('rethrows filesystem effect errors by identity across the Rust task', async () => {
  const thrown = { source: 'filesystem' }
  const policy: SandboxPolicy = { mode: 'read-only', workspaceRoot: '/fixture' }
  const result = sandboxGlue<Promise<readonly string[]>>('bwrapProfile', [policy, {}, 'full', []], {
    grantLayers: () => [],
    realpath: () => Promise.reject(thrown),
  })
  await expect(result).rejects.toBe(thrown)
})
