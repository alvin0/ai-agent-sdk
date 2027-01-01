import { readFileSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import type { SdkLogger, SkillReference } from '@alvin0/ai-agent-sdk-core/skills'
import { discoverFileSystemSkills, fileSystemSkillProviderPlugin, fileSystemSkills,
  type FileSystemSkillIoEvent } from '@alvin0/ai-agent-sdk-skill-filesystem'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const logger: SdkLogger = {
  child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {},
}

async function create(root: string, name: string) {
  const folder = join(root, 'skills', name)
  await mkdir(folder, { recursive: true })
  const skill = join(folder, 'SKILL.md')
  await writeFile(skill, ['---', 'name: ' + name, 'description: Guide.', '---', 'Read me.'].join('\n'))
  await writeFile(join(folder, 'guide.md'), 'details')
  return skill
}

async function project(root: string) {
  const cwd = join(root, 'app')
  await mkdir(join(root, '.git'))
  await mkdir(cwd)
  const skill = await create(join(root, '.agents'), 'review')
  await create(join(cwd, '.dsh'), 'local')
  const events: unknown[] = []
  const options = { id: 'desk', cwd, includeProjectDsh: true }
  const onIo = (e: FileSystemSkillIoEvent) => {
    events.push([e.phase, e.operation, e.skillId ?? null, e.bytesRead, e.entriesScanned ?? null])
  }
  const rows = await discoverFileSystemSkills({ ...options, onIo })
  const plugin = fileSystemSkillProviderPlugin(options)
  const query = { logger, signal: new AbortController().signal }
  const catalog = await plugin.list(query)
  const first = catalog.candidates[0]
  if (!first?.locator) throw new Error('expected skill')
  const reference: SkillReference = { provider: plugin.id, source: first.source, id: first.id,
    locator: first.locator, catalogRevision: catalog.revision }
  const loaded = await plugin.load(reference, query)
  const resource = await plugin.readResource?.(reference, 'guide.md', query)
  await writeFile(skill, '---\nname: review\ndescription: Updated guide.\n---\nEdited.')
  const changed = await plugin.list(query)
  return { rows: rows.map(row => [row.id, row.source, row.provider]), events, resource,
    revisionChanged: catalog.revision !== changed.revision, instructions: loaded?.instructions,
    stale: (await plugin.load(reference, query)) === undefined }
}

it('discovers project skills and revalidates runtime references', async () => {
  const root = await mkdtemp(join(tmpdir(), 'fixture-project-'))
  try {
    const report = await project(root)
    expect(report).toEqual(JSON.parse(readFileSync(join(file, 'skill_file_project.json'), 'utf8')))
    const provider = fileSystemSkills({ roots: [{ path: join(root, '.agents/skills'), source: ' ' }] })
    await expect(provider.list({})).rejects.toThrow(/source/)
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
