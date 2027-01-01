import { ToolCallId } from '@alvin0/ai-agent-sdk-core'
import {
  createSkillTools, dispatchToolCall, resolveSkillOptions, SKILL_CANDIDATE_LIMITS, ToolRegistry,
} from '@alvin0/ai-agent-sdk-core/agent'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  defineSkill, defineSkillProvider, defineSkillProviderPlugin, SkillCatalog,
} from '@alvin0/ai-agent-sdk-core/skills'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const invocation = { modelInvocable: true, userInvocable: false }
const candidate = { id: 'help', name: 'Help', description: 'Support.', provider: 'registry', source: 'app' }
const inline = defineSkill({ id: 'direct', description: 'Direct.', instructions: 'Apply.' })

async function failure(run: () => unknown) {
  try { await run() } catch (error) {
    if (error instanceof Error) return error.message
    throw error
  }
  throw new Error('Expected provider failure')
}

async function checks() {
  const plugin = defineSkillProviderPlugin({
    id: 'probe',
    async list() {
      const row = { ...candidate, provider: 'probe', name: '' }
      return { candidates: [row], revision: 'v' }
    },
    async load() { return undefined },
  })
  const strict = await failure(() => new SkillCatalog([plugin], { strictCandidates: true }).discover())
  const duplicate = await failure(() => new SkillCatalog([inline, plugin, plugin]))
  const missing = await failure(() => new SkillCatalog([inline], { allowedSkillIds: ['help'] }).discover())
  const canceled = new AbortController()
  canceled.abort(new Error('leave'))
  const aborted = await failure(() => new SkillCatalog([plugin]).discover({ signal: canceled.signal }))
  return { strict, duplicate, missing, aborted }
}

async function searchForExamples(catalog: SkillCatalog) {
  const tools = new ToolRegistry()
  for (const tool of createSkillTools(catalog, resolveSkillOptions(undefined), () => ({}))) tools.register(tool)
  const search = await dispatchToolCall({
    catalog: tools, position: { turn: 1, step: 1 }, signal: new AbortController().signal,
    call: {
      callId: ToolCallId('p'), toolName: 'search_skill_resources',
      rawArguments: JSON.stringify({ skillId: 'help', query: 'Examples' }),
    },
  })
  if (search.isError) throw new Error(search.error.message)
  return search.value
}

it('discovers, activates and restores references for caller skill providers', async () => {
  const log: unknown[] = []
  let revision = 'v1'
  const registry = defineSkillProviderPlugin({
    id: 'registry',
    async list({ allowedSkillIds }) {
      log.push(['list', allowedSkillIds])
      const row = { ...candidate, invocation, locator: { group: 3 } }
      return { candidates: [row, { ...row, id: 'invalid', name: '' }], revision }
    },
    async load(reference) {
      log.push(['load', reference])
      return {
        id: reference.id, description: 'Details.', instructions: 'Assist.',
        resourceManifest: [{ path: 'examples.md' }], resourceBase: { kind: 'opaque', value: 'docs' },
      }
    },
    async readResource(reference, path) {
      log.push(['read', reference, path])
      return 'Examples.'
    },
  })
  const legacy = defineSkillProvider({
    id: 'local', kind: 'skill-provider',
    async list() { return [{ ...candidate, id: 'old', provider: 'local', invocation }] },
    async load(row) { return { id: row.id, description: 'Old.', instructions: 'Edit.' } },
  })
  const diagnostics: unknown[] = []
  const catalog = new SkillCatalog([inline, registry, legacy], {
    allowedSkillIds: ['help', 'direct', 'old'], onDiagnostic: item => { diagnostics.push(item) },
  })
  const listed = await catalog.discover()
  const help = await catalog.activate('help')
  const old = await catalog.activate('old')
  const read = await catalog.readResource('help', 'examples.md')
  const resources = catalog.activatedResources('help')
  const active = catalog.activatedSummaries()
  const refs = catalog.activatedSkillReferences()
  catalog.clearActivations()
  const saved = catalog.validateReferenceOwner(refs[0])
  const restored = await catalog.restoreReference(saved)
  const renewed = catalog.activatedSkillReferences()
  const search = await searchForExamples(catalog)
  revision = 'v2'
  await catalog.discover()
  const after = catalog.activatedSummaries()
  const report = {
    limits: SKILL_CANDIDATE_LIMITS, search, listed, help, old, read, resources, active, refs,
    restored, renewed, after, diagnostics, log,
    checks: await checks(),
  }
  expect(report).toEqual(JSON.parse(readFileSync(join(file, 'skill_catalog.json'), 'utf8')))
})
