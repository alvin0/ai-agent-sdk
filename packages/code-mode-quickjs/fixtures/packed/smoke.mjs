import assert from 'node:assert/strict'
import { createAgentRuntime, ModelAdapter, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { createCodeModeTool } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const double = defineTool({
  name: 'double',
  description: 'Double a number.',
  parameters: { type: 'object', properties: { n: { type: 'number' } }, required: ['n'] },
  execute({ n }) { return n * 2 },
})

class ScriptedModel extends ModelAdapter {
  round = 0
  constructor(code) {
    super()
    this.code = code
  }
  async resolveModel(provider, id) { return { provider, id, name: id } }
  async *stream() {
    if (++this.round === 1) {
      yield { type: 'block-end', index: 0, block: {
        type: 'tool-call', id: ToolCallId('packed-code'), name: 'run_code',
        arguments: JSON.stringify({ code: this.code }),
      } }
      yield { type: 'finish', reason: { kind: 'tool-calls' } }
      return
    }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

async function runProgram(mode, code) {
  const executor = createQuickJsCodeExecutor({ mode })
  const tool = createCodeModeTool({ executor })
  const provider = defineModelProviderPlugin({
    id: 'packed', routes: ['packed'], displayName: 'Packed test model',
    setup(registrar) { registrar.registerAdapter(new ScriptedModel(code)) },
  })
  const runtime = await createAgentRuntime({ providers: [provider] })
  const outputs = []
  try {
    const session = runtime.agent({
      id: 'packed-code', model: { provider: 'packed', id: 'scripted' }, instructions: 'Run the code.',
      mode: 'basic', tools: [tool, double], compaction: false,
    }).createSession({ experimentalPrograms: [{ tool: tool.name, allow: ['double'], maxCalls: 1 }] })
    const response = await session.run('Start.', { onEvent(event) {
      if (event.type === 'tool-result') outputs.push(event.output)
    } })
    assert.equal(response.text, 'done')
    assert.deepEqual(outputs[0]?.value, { result: 42, toolsUsed: [{ name: 'double', calls: 1, failed: 0 }] })
  } finally {
    await runtime.close()
  }
}

await runProgram('async', 'return await tools.double({n: 21})')
await runProgram('sync', 'return tools.double({n: 21})')
