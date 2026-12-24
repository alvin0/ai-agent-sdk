import { readFileSync, writeFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { defineAgent } from '../../packages/core/src/agent/define/definition.ts'
import type { AgentSessionTeamPort } from '../../packages/core/src/agent/define/session-contract.ts'
import { defineSkill } from '../../packages/core/src/agent/skill/index.ts'
import { defineTool } from '../../packages/core/src/agent/tool/definition.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'

const fixture = new URL('../fixtures/parity/agent-definition/session-catalog.json', import.meta.url)
const inputs = [
  { source: true, access: 'reporting' },
  { source: true, allowed: [], access: false },
  { source: false, allowed: ['catalog-skill'] },
  { source: false },
] as const

it('replays the TypeScript session catalog and team tool decisions', async () => {
  const primary = defineTool({ name: 'primary', description: 'Session fixture tool.',
    parameters: { type: 'object' }, execute: () => null })
  const teamTool = defineTool({ name: 'team_tool', description: 'Team fixture tool.',
    parameters: { type: 'object' }, execute: () => null })
  const records = []
  for (const input of inputs) {
    const seen: string[] = []
    const team: AgentSessionTeamPort = {
      attach: () => undefined,
      instructionsFor: () => '',
      toolsFor(member, access) {
        seen.push(member + '/' + access)
        return [teamTool]
      },
    }
    const definition = defineAgent({
      id: 'session-catalog-fixture', instructions: 'Check the catalog.',
      provider: 'fixture', model: 'gpt-6-luna', tools: [primary],
      ...(input.source ? { skills: [defineSkill({
        id: 'catalog-skill', description: 'Catalog fixture skill.', instructions: 'Check the context.',
      })] } : {}),
      ...('allowed' in input ? { skillIds: input.allowed } : {}),
    })
    const session = definition.createSession({
      registry: new ModelRegistry(), team: { team, name: 'member',
        ...('access' in input ? { tools: input.access } : {}) },
    })
    try {
      records.push({ input, output: { tools: session.effectiveCatalog()?.names(),
        skillCatalog: session.skills !== undefined, teamCalls: seen } })
    } finally {
      await session.close()
    }
  }
  if (process.env.SDK_RECORD_SESSION_CATALOG === '1') {
    writeFileSync(fixture, JSON.stringify(records, null, 2) + '\n')
  }
  expect(records).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
