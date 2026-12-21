import { mkdtemp, realpath, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { expect, it } from 'vitest'
import { localSandbox, type LocalSandboxOptions } from '@alvin0/ai-agent-sdk-sandbox-node'
import { normalizePath, type SandboxPolicy } from '@alvin0/ai-agent-sdk-sandbox'
import rows from '../fixtures/parity/sandbox-node/local-profile.json'

// The recording includes the Linux host's failed Seatbelt validation.
it.skipIf(process.platform !== 'linux').each(rows)('replays local confinement for $variant', async ({
  options, argv, policy, result,
}) => {
  const directory = await mkdtemp(join(tmpdir(), 'sandbox-local-parity-'))
  try {
    const root = normalizePath(await realpath(directory))
    const provider = localSandbox(options as LocalSandboxOptions)
    const actual = provider.confine(argv, { ...policy, workspaceRoot: root } as SandboxPolicy)
    if (result.error !== undefined) {
      await expect(actual).rejects.toMatchObject(result.error)
    } else if (result.value !== undefined) {
      const expected = { ...result.value, argv: result.value.argv.map(arg => arg.replaceAll('/fixture', root)) }
      const value = await actual
      expect(value).toEqual(expected)
      expect(Object.isFrozen(value)).toBe(true)
      expect(Object.isFrozen(value.argv)).toBe(true)
    } else {
      throw new Error('Missing TypeScript recording')
    }
  } finally {
    await rm(directory, { recursive: true, force: true })
  }
})
