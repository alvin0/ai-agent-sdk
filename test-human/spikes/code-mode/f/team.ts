import { defineAgent, ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import { createManagedAgentTeam } from '@alvin0/ai-agent-sdk-core/agent'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { listOwners, instructions } from './fixture.ts'
import { log } from './record.ts'
import { program, Script } from './script-model.ts'

for (const role of ['open', 'listed', 'omitted']) {
  const id = 'team-' + role
  const registry = new ModelRegistry()
  const script = new Script(id, (round, names) => {
    if (round !== 1) return 'done'
    if (names.includes('run_code')) return program('return (await tools.list_owners({})).length')
    return { name: 'list_owners', args: {} }
  })
  const remove = registry.registerAdapter(['fixture'], script)
  const base = { instructions, provider: 'fixture', model: 'scripted' }
  const team = createManagedAgentTeam({ registry, lead: defineAgent({ ...base, id: 'lead' }),
    workerTemplate: defineAgent({ ...base, id: 'analyst', tools: [listOwners],
      experimentalCodeMode: { provider: codeMode({ executor: createQuickJsCodeExecutor() }) } }),
    roles: [{ name: 'listed', description: 'restricted', tools: ['run_code', 'list_owners'] },
      { name: 'omitted', description: 'restricted', tools: ['list_owners'] }],
    autoLeadCoordination: false, progressUpdates: false, onWorkerEvent: (_, e) => log(id, 'event', e) })
  try {
    const worker = await team.spawn({ task: 'Count owners.', ...(role === 'open' ? {} : { role }) })
    log(id, 'worker', await team.awaitWorker(worker.name, { timeoutMs: 10000 }))
    log(id, 'snapshot', team.snapshot())
  } finally { await team.dispose(); remove() }
}
