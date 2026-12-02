import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { listRows, listOwners, instructions, model } from './fixture.ts'
import { plugins, Script } from './script-model.ts'
import { log, rounds } from './record.ts'

const providers = plugins(new Script('quickstart', () => 'ready'))

const runtime = await createAgentRuntime({
  providers, experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
})
const agent = runtime.agent({
  id: 'analyst', model, instructions, tools: [listRows, listOwners],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'], maxCalls: 50 },
})
const session = agent.createSession({ experimentalCodeMode: { allow: ['list_rows'], maxCalls: 10 } })

try {
  const response = await session.run('Say ready.', { onEvent: e => log('quickstart', 'event', e) })
  rounds('quickstart', response.report)
  if (response.text !== 'ready') throw Error(JSON.stringify(response.report.errors))
} finally { await runtime.close() }
