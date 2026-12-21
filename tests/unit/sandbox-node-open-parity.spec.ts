import { mkdtemp, readFile, rm, symlink, writeFile } from 'node:fs/promises'
import { readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { SandboxDeniedError, type FsFence, type PathResolver } from '@alvin0/ai-agent-sdk-sandbox'
import { openConfinedWrite, writeConfinedFile } from '@alvin0/ai-agent-sdk-sandbox-node'
import { expect, it } from 'vitest'

interface Fixture {
  scenario: 'open' | 'append' | 'truncate' | 'symlink' | 'changed-parent' | 'resolver-error'
  effects: string[]
  error: { name: string; code: string | null; original: boolean } | null
  content: string
}
const fixtures = JSON.parse(readFileSync(
  new URL('../fixtures/parity/sandbox-node/open-write.json', import.meta.url), 'utf8',
)) as Fixture[]

it.each(fixtures.filter(({ scenario }) => process.platform !== 'win32' || scenario !== 'symlink'))(
  'replays confined write $scenario',
  async ({ scenario, effects: expectedEffects, error: expectedError, content }) => {
    const directory = await mkdtemp(join(tmpdir(), 'sdk-confined-open-'))
    const path = join(directory, 'subject')
    try {
      const effects: string[] = []
      const failure = new Error('resolver failure')
      const target = join(directory, 'target')
      await writeFile(target, 'outside')
      if (scenario === 'symlink') await symlink(target, path)
      else await writeFile(path, 'old')
      const resolver: PathResolver = {
        async exists() { return true },
        async realpath() {
          effects.push('realpath')
          if (effects.length > 1 && scenario === 'resolver-error') throw failure
          return effects.length > 1 && scenario === 'changed-parent' ? '/changed' : directory
        },
      }
      const fence = {
        async assertWritable() { effects.push('assertWritable') },
        writableRoots: [directory],
      } as unknown as FsFence
      let error = null
      try {
        if (scenario === 'append' || scenario === 'truncate') {
          await writeConfinedFile(fence, path, 'new', { resolver, truncate: scenario === 'truncate' })
        } else {
          await (await openConfinedWrite(fence, path, { resolver })).close()
        }
      } catch (caught) {
        const typed = caught as Error & { code?: string }
        if (expectedError?.name === 'SandboxDeniedError') expect(caught).toBeInstanceOf(SandboxDeniedError)
        error = { name: typed.name, code: typed.code ?? null, original: caught === failure }
      }
      expect({ effects, error, content: await readFile(path, 'utf8') }).toEqual({
        effects: expectedEffects, error: expectedError, content,
      })
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
)
