import { link, mkdir, mkdtemp, realpath, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'
import { expect, it } from 'vitest'
import { findAliasedPaths } from '@alvin0/ai-agent-sdk-sandbox-node'
import rows from '../fixtures/parity/sandbox-node/aliases.json'

it.skipIf(process.platform === 'win32').each(rows)('replays alias scan for $roots with $options', async ({
  roots, options, expected,
}) => {
  const directory = await mkdtemp(join(tmpdir(), 'sdk-aliases-'))
  try {
    const root = await realpath(directory)
    await mkdir(join(root, 'tree', 'branch'), { recursive: true })
    await writeFile(join(directory, 'original'), '')
    await link(join(directory, 'original'), join(directory, 'tree', 'alias'))
    await link(join(directory, 'original'), join(directory, 'tree', 'branch', 'nested'))
    await symlink(join(directory, 'tree'), join(directory, 'tree', 'branch', 'loop'))
    const actual = await findAliasedPaths(roots.map(path => join(directory, path)), options)
    expect({ ...actual, aliased: actual.aliased.map(path => relative(root, path)).sort() }).toEqual(expected)
    expect(Object.isFrozen(actual)).toBe(true)
    expect(Object.isFrozen(actual.aliased)).toBe(true)
  } finally {
    await rm(directory, { recursive: true, force: true })
  }
})
