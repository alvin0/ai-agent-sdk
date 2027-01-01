import { readFileSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { fileSystemSkills } from '@alvin0/ai-agent-sdk-skill-filesystem'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(file, 'skill_file_policy.json')

async function exercise(root: string) {
  const directory = join(root, 'review')
  await mkdir(join(directory, 'agents'), { recursive: true })
  const text = ['---', 'name: review', 'description: Review a change.', '---', 'Use the checklist.']
  await writeFile(join(directory, 'SKILL.md'), text.join('\n'))
  const policy = join(directory, 'agents', 'openai.yaml')
  const provider = fileSystemSkills({ roots: [{ path: root, source: 'project-agents' }] })
  await writeFile(policy, 'policy:\n  allow_implicit_invocation: false # explicit only\n')
  const [item] = await provider.list({})
  if (!item) throw new Error('Missing review')
  const loaded = await provider.load(item, {})
  await writeFile(policy, 'policy: { allow_implicit_invocation: true }\n')
  const [updated] = await provider.list({})
  await writeFile(policy, 'policy:\n  allow_implicit_invocation: "false"\n')
  await expect(provider.list({})).rejects.toThrow(/skill metadata/)
  return { discovered: item.invocation, loaded: loaded?.invocation, updated: updated?.invocation }
}

it('applies skill policy on discovery, activation and subsequent discovery', async () => {
  const root = await mkdtemp(join(tmpdir(), 'fixture-skill-policy-'))
  try {
    const report = await exercise(root)
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})

it('rejects aliases, duplicate policy keys and excessive YAML during discovery', async () => {
  const root = await mkdtemp(join(tmpdir(), 'fixture-skill-policy-'))
  try {
    const directory = join(root, 'review')
    await mkdir(join(directory, 'agents'), { recursive: true })
    const text = ['---', 'name: review', 'description: Review a change.', '---', 'Read.']
    await writeFile(join(directory, 'SKILL.md'), text.join('\n'))
    const policy = join(directory, 'agents', 'openai.yaml')
    const provider = fileSystemSkills({ roots: [root] })
    const reject = async (document: string, reason: string) => {
      await writeFile(policy, document)
      await expect(provider.list({})).rejects.toThrow("skill metadata '" + policy + "' " + reason)
    }
    await reject('a: &flag true\npolicy: {allow_implicit_invocation: *flag}', 'contains unsupported YAML aliases')
    await reject('policy: {}\npolicy: {}\n', 'is invalid YAML: ')
    await reject('notes: ' + '['.repeat(16) + '1' + ']'.repeat(16), 'exceeds YAML depth 16')
    await reject('notes: [' + '1,'.repeat(4095) + ']', 'exceeds 4096 YAML nodes')
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
