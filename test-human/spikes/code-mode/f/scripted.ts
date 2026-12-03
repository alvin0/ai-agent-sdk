import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { cases } from './cases.ts'
import { model, listRows, listOwners, instructions } from './fixture.ts'
import { log, rounds } from './record.ts'
import { plugins, Script } from './script-model.ts'

for (const c of cases.filter(c => !process.argv[2] || c.id === process.argv[2])) {
  const executor = createQuickJsCodeExecutor({ mode: c.sync ? 'sync' : 'async' })
  const runtime = await createAgentRuntime({ providers: plugins(new Script(c.id, c.step)),
    experimentalCodeMode: codeMode({ executor }) })
  try {
    const agent = runtime.agent({ id: 'qa', model, tools: [listRows, listOwners], instructions,
      maxTurns: 5, experimentalCodeMode: true, ...c.agent })
    const r = await agent.createSession(c.session).run(c.prompt, { onEvent: e => log(c.id, 'event', e) })
    rounds(c.id, r.report)
    log(c.id, 'result', { status: r.report.status, text: r.text, errors: r.report.errors })
  } catch (e) { log(c.id, 'error', String(e)) } finally { await runtime.close() }
}
