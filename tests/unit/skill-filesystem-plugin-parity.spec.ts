import { describe, expect, it, vi } from 'vitest'
import { fileSystemSkillProviderPlugin } from '../../packages/skill-filesystem/src/provider/plugin.ts'
import fixture from '../fixtures/parity/skill-filesystem/plugin.json' with { type: 'json' }
import type { SdkLogger, SkillReference } from '@alvin0/ai-agent-sdk-core/skills'

vi.mock('../../packages/skill-filesystem/src/provider/filesystem-provider.ts', () => ({
  fileSystemSkills: () => ({
    id: 'recorded',
    async list({ allowedSkillIds }: { allowedSkillIds?: string[] }) {
      return fixture.catalog.filter(({ id }) => allowedSkillIds?.includes(id) ?? true)
    },
    async load({ id }: SkillReference) { return id },
    async readResource({ id }: SkillReference, path: string) { return id + ':' + path },
  }),
}))

describe('filesystem skill plugin TypeScript recording', () => {
  const noop = () => undefined
  const logger: SdkLogger = {
    child: () => logger, trace: noop, debug: noop, info: noop, warn: noop, error: noop, fatal: noop,
  }
  const lookup = { signal: new AbortController().signal, logger }
  it('preserves catalog order and the revision derived from the published rows', async () => {
    const plugin = fileSystemSkillProviderPlugin()
    await expect(plugin.list(lookup)).resolves.toEqual(fixture.listed)
  })

  it.each(fixture.cases)('matches a reference as published by the provider', async ({ reference, load, resource }) => {
    const plugin = fileSystemSkillProviderPlugin()
    const request = { ...reference, catalogRevision: fixture.listed.revision }
    expect(await plugin.load(request, lookup) ?? null).toBe(load)
    expect(await plugin.readResource?.(request, 'guide.md', lookup) ?? null).toBe(resource)
  })
})
