import { expect, it, vi } from 'vitest'
import { SkillCatalog, defineSkill, defineSkillProvider, type SkillCandidate } from '@alvin0/ai-agent-sdk-core/agent'

const providerId = 'fixture-provider'

function candidate(id: string): SkillCandidate {
  return {
    id, name: id, description: 'Fixture skill.', source: 'fixture', provider: providerId,
    invocation: { modelInvocable: true, userInvocable: true },
  }
}

function provider(candidates: readonly SkillCandidate[]) {
  return defineSkillProvider({
    kind: 'skill-provider', id: providerId,
    list: async () => candidates,
    load: async () => undefined,
  })
}

it('rejects provider duplicates ahead of count overflow without serializing either candidate', async () => {
  const diagnostics: string[] = []
  const toJSON = vi.fn(() => { throw new Error('should remain unread') })
  const catalog = new SkillCatalog([provider([
    candidate('kept'),
    { ...candidate('kept'), toJSON },
    { ...candidate('overflow'), toJSON },
  ] as readonly SkillCandidate[])], {
    maxSkills: 1,
    onDiagnostic: diagnostic => { diagnostics.push(diagnostic.reason) },
  })
  expect((await catalog.discover()).map(skill => skill.id)).toEqual(['kept'])
  expect(diagnostics).toEqual(['duplicate-id', 'candidate-limit'])
  expect(toJSON).not.toHaveBeenCalled()
})

it('filters disallowed identities before inspecting their serialized bytes', async () => {
  const toJSON = vi.fn(() => { throw new Error('should remain unread') })
  const catalog = new SkillCatalog([provider([
    { ...candidate('blocked'), toJSON },
    candidate('kept'),
  ] as readonly SkillCandidate[])], { maxSkills: 1, allowedSkillIds: ['kept'] })
  expect((await catalog.discover()).map(skill => skill.id)).toEqual(['kept'])
  expect(toJSON).not.toHaveBeenCalled()
})

it('emits the byte diagnostic before preserving an exact strict serialization error', async () => {
  const failure = new Error('sample serialization failed')
  const diagnostics: string[] = []
  const broken = { ...candidate('broken'), toJSON() { throw failure } }
  const catalog = new SkillCatalog([provider([broken])], {
    strictCandidates: true,
    onDiagnostic: diagnostic => { diagnostics.push(diagnostic.reason) },
  })
  await expect(catalog.discover()).rejects.toBe(failure)
  expect(diagnostics).toEqual(['catalog-byte-limit'])
})

it('checks a direct skill byte overflow before its count after provider discovery', async () => {
  const direct = defineSkill({
    id: 'direct', name: 'Direct', description: 'Fixture skill.', instructions: 'S'.repeat(300),
  })
  const maxCatalogBytes = new TextEncoder().encode(JSON.stringify(direct)).byteLength + 1
  const catalog = new SkillCatalog([provider([candidate('kept')]), direct], { maxSkills: 1, maxCatalogBytes })
  await expect(catalog.discover()).rejects.toThrow(`skill catalog exceeds ${maxCatalogBytes} serialized bytes`)
})
