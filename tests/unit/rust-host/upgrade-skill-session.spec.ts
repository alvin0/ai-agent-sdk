import { defineAgent, ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import { defineSkill, defineSkillProviderPlugin, type SkillSource } from '@alvin0/ai-agent-sdk-core/skills'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it, onTestFinished } from 'vitest'
import { answer, batch, call, Script } from './upgrade-fixture'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const read = (id: string) => batch(call(id, 'read_skill_resource', JSON.stringify({
  skillId: 'help', path: 'guide.md', section: null,
})))
const load = (id: string) => call(id, 'load_skill', '{"skillId":"help"}')

function catalog(log: unknown[]) {
  return defineSkillProviderPlugin({
    id: 'registry',
    async list({ cwd }) {
      log.push(['list', cwd])
      const candidate = {
        id: 'help', name: 'Help', description: 'Support.', provider: 'registry', source: 'app',
        invocation: { modelInvocable: true, userInvocable: true }, locator: { group: 3 },
      }
      return { candidates: [candidate], revision: 'v1' }
    },
    async load(reference) {
      log.push(['load', reference.id])
      return {
        id: reference.id, description: 'Details.', instructions: 'Assist.',
        resourceManifest: [{ path: 'guide.md' }], resourceBase: { kind: 'opaque', value: 'docs' },
      }
    },
    async readResource(reference, path) {
      log.push(['read', reference.id, path])
      return 'Advice.'
    },
  })
}

async function scenario(includeBatch: boolean) {
  const log: unknown[] = []
  const agent = defineAgent({
    id: 'desk', instructions: 'Policy.', provider: 'p', model: 'test',
    // Exercise the JS entry point. The 0.1.19 overload exposes plugins only on runtime definitions.
    skills: [catalog(log) as unknown as SkillSource],
  })
  const registry = new ModelRegistry()
  const direct = call('local', 'load_skill', '{"skillId":"inline"}')
  const model = new Script([batch(load('a'), direct), batch(load('b')), read('c'), answer(), read('d'), answer()])
  registry.registerAdapter(['p'], model)
  const handler = ({ source, id, loadReason }: { source: string, id?: string, loadReason: string }) => {
    log.push(['hook', source, id ?? null, loadReason])
  }
  const extra = defineSkill({ id: 'inline', description: 'Notes.', instructions: 'Apply.' })
  const options = {
    registry, skillCwd: '/project', skills: [extra],
    ...(includeBatch && { hooks: { afterToolBatch() { log.push('turn-batch') } } }),
    lifecycleHooks: {
      InstructionsLoaded: [{ handler }],
      ...(includeBatch && { PostToolBatch: [{ handler() { log.push('post-batch') } }] }),
    },
  }
  const first = agent.createSession(options)
  onTestFinished(() => first.close())
  const initial = await first.run('One.')
  const snapshot = first.snapshot()
  const next = agent.resumeSession({ ...options, snapshot })
  onTestFinished(() => next.close())
  const before = next.snapshot().skills
  const second = await next.run('Again.')
  const requests = model.requests.map(r => [r.system, r.tools?.map(tool => tool.name)])
  return {
    log, requests, saved: snapshot.skills, before, after: next.snapshot().skills,
    replies: [initial.text, second.text],
  }
}

it('discovers, orders activation between batch hooks and resumes saved references', async () => {
  const report = [await scenario(false), await scenario(true)]
  expect(report).toEqual(JSON.parse(readFileSync(join(file, 'skill_session.json'), 'utf8')))
})

it("discovers skills for each manual checkpoint before looking for an eligible prefix", async () => {
  const log: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = defineAgent({
    id: "desk", instructions: "Policy.", provider: "p", model: "test",
    skills: [catalog(log) as unknown as SkillSource], compaction: { auto: false },
  })
  const session = agent.createSession({ registry, skillCwd: "/project" })
  onTestFinished(() => session.close())
  const results = [await session.compact(), await session.compact()]
  expect({ log, results }).toEqual(JSON.parse(readFileSync(join(file, "skill_compaction.json"), "utf8")))
})
