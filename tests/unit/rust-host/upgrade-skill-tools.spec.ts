import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { ToolCallId } from '@alvin0/ai-agent-sdk-core'
import {
  SkillCatalog, ToolRegistry, createSkillTools, defineSkill, dispatchToolCall, renderSkillCatalog, resolveSkillOptions,
} from '@alvin0/ai-agent-sdk-core/agent'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const skill = defineSkill({
  id: 'guide', name: 'Guide', description: 'Triage.', whenToUse: 'For incidents.', instructions: 'Assess first.',
  resources: { 'level.md': '# Levels\nStart.\n## High\nPage now.\n## Low\nWait.' },
})
const hidden = defineSkill({
  id: 'hidden', description: 'Internal.', instructions: 'Secret.', invocation: { modelInvocable: false },
})

async function execute(catalog: ToolRegistry, toolName: string, args: unknown) {
  const result = await dispatchToolCall({
    catalog, call: { callId: ToolCallId('call'), toolName, rawArguments: JSON.stringify(args) },
    position: { turn: 1, step: 1 }, signal: new AbortController().signal,
  })
  if (result.isError) return { message: result.error.message, meta: result.meta }
  return { value: result.value, meta: result.meta }
}

it('renders, gates, activates, searches and slices a skill', async () => {
  const catalog = new SkillCatalog([skill, hidden])
  const options = resolveSkillOptions(undefined)
  const prompt = renderSkillCatalog('Policy.', await catalog.discover(), options)
  const tools = createSkillTools(catalog, options, () => ({}))
  const schemas = tools.map(({ name, description, parameters }) => ({ name, description, parameters }))
  const registry = new ToolRegistry()
  for (const tool of tools) registry.register(tool)
  const load = (skillId: string) => execute(registry, 'load_skill', { skillId })
  const read = (section: string | null, offset = 0, maxChars = 80) =>
    execute(registry, 'read_skill_resource', { skillId: 'guide', path: 'level.md', section, offset, maxChars })
  const report = {
    options, prompt, schemas,
    before: await read(null), missing: await load('unknown'), denied: await load('hidden'),
    load: await load('guide'), repeat: await load('guide'),
    search: await execute(registry, 'search_skill_resources', { skillId: 'guide', query: 'Page' }),
    whole: await read(null), section: await read('High'), chunk: await read('High', 2, 5),
  }
  expect(report).toEqual(JSON.parse(readFileSync(join(file, 'skill_tools.json'), 'utf8')))
})
