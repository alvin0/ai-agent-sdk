import { readFileSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineSkill, SkillCatalog } from '@alvin0/ai-agent-sdk-core/agent'
import { fileSystemSkills } from '@alvin0/ai-agent-sdk-skill-filesystem'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(file, 'skill_sources.json')
const path = 'references/steps.md'

async function local() {
  const skill = defineSkill({
    id: 'first', name: 'First', description: 'First skill.', instructions: 'Start here.',
    resources: { [path]: 'alpha', 'other.md': '🍎' },
  })
  const next = defineSkill({ id: 'second', description: 'Second skill.', instructions: 'Finish.' })
  const catalog = new SkillCatalog([skill, next])
  const listed = await catalog.discover()
  const before = catalog.isActivated('first')
  const loaded = await catalog.activate('first')
  const missing = (await catalog.load('absent')) ?? null
  const after = catalog.isActivated('first')
  const active = catalog.activatedSummaries()
  return { listed, before, after, missing, instructions: loaded?.instructions,
    manifest: catalog.activatedResources('first'), active }
}

async function files(root: string) {
  const directory = join(root, 'review')
  await mkdir(join(directory, 'references'), { recursive: true })
  const text = ['---', 'name: review', 'description: Review a change.', 'metadata:',
    '  when_to_use: Before release.', '---', '# Review', 'Use the checklist.', '']
  await writeFile(join(directory, 'SKILL.md'), text.join('\n'))
  await writeFile(join(directory, path), 'First\nSecond\n')
  const provider = fileSystemSkills({ roots: [{ path: root, source: 'project-agents' }] })
  const [candidate] = await provider.list({})
  if (!candidate) throw new Error('Missing skill')
  const { id, name, description, whenToUse, source, invocation } = candidate
  const loaded = await provider.load(candidate, {})
  const resource = await provider.readResource?.(candidate, path, {})
  return { id, name, description, whenToUse, source, invocation, provider: candidate.provider,
    instructions: loaded?.instructions, manifest: loaded?.resourceManifest, resource }
}

it('compares skill activation, manifests and resources on disk', async () => {
  const root = await mkdtemp(join(tmpdir(), 'fixture-skills-'))
  try {
    const report = { local: await local(), files: await files(root) }
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
