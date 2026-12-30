import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  createAgentRuntime, ModelAdapter, ToolCallId, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { createCodeModeTool, type CodeModeExecutor } from '@alvin0/ai-agent-sdk-code-mode'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'code_program.json')

class Scripted extends ModelAdapter {
  private sent = false
  constructor(private readonly name: string, private readonly code: string) { super() }
  override async resolveModel(provider: string, id: string) { return { provider, id, name: id } }
  override async * stream(): AsyncGenerator<StreamChunk> {
    if (!this.sent) {
      this.sent = true
      const args = JSON.stringify({ code: this.code })
      const block = { type: 'tool-call', id: ToolCallId('code-1'), name: this.name, arguments: args } as const
      yield { type: 'block-end', index: 0, block }
      yield { type: 'finish', reason: { kind: 'tool-calls' } }
      return
    }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

function scripted(trace: unknown[]): CodeModeExecutor {
  return {
    id: 'fixture',
    async execute({ code, prelude, catalog, limits, signal }, bridge) {
      trace.push({ code, prelude, catalog, limits, aborted: signal.aborted })
      if (code === 'fail') return { logs: [], error: { code: 'GUEST', message: 'script failed' } }
      if (code === 'oversize') return { result: 'ab'.repeat(70), logs: ['line one', 'line two'] }
      const child = await bridge.call('double', { n: 21 }, { retain: true })
      if (code === 'approval') {
        trace.push(child)
        return { result: child.ok, logs: [] }
      }
      if (!child.ok || !child.handle) throw new Error('Expected a retained child value')
      trace.push({ ...child, handle: Boolean(child.handle) })
      const loaded = bridge.load(child.handle)
      if (!loaded.ok) throw new Error('Missing child value')
      trace.push({ ...loaded, provenance: { ...loaded.provenance, storedAt: typeof loaded.provenance.storedAt } })
      trace.push(bridge.load('missing'))
      trace.push(await bridge.call('outside', {}))
      trace.push(await bridge.call('double', { n: 7 }))
      return { logs: ['answer'], result: loaded.value }
    },
  }
}

async function sample(code: string) {
  const trace: unknown[] = []
  const double = defineTool({
    name: 'double', description: 'Double a number.',
    parameters: { type: 'object', properties: { n: { type: 'number' } }, required: ['n'] },
    async execute(args: { n: number }) { trace.push(args); return { value: args.n * 2 } },
  })
  const program = createCodeModeTool({
    executor: scripted(trace), prelude: 'const helper = 1',
    limits: { maxLogBytes: 10, maxResultBytes: 100, maxSourceBytes: 12 },
  })
  const runtime = await createAgentRuntime({ providers: [defineModelProviderPlugin({
    id: 'fixture', routes: ['fixture'], displayName: 'fixture',
    setup(registrar) { registrar.registerAdapter(new Scripted(program.name, code)) },
  })] })
  try {
    const session = runtime.agent({
      id: 'code', model: { provider: 'fixture', id: 'scripted' }, instructions: 'Use code.',
      mode: 'basic', tools: [program, double], maxTurns: 4, compaction: false,
    }).createSession({
      experimentalPrograms: [{ tool: program.name, allow: ['double'], maxCalls: 2 }],
      interceptors: [{ name: 'ask', async before(call) {
        return code === 'approval' && call.toolName === 'double' ? { kind: 'ask' } : { kind: 'allow' }
      } }],
    })
    await session.run('Start.', { onEvent(event) {
      if (event.type === 'tool-result') trace.push(event.output)
    } })
    return trace
  } finally { await runtime.close() }
}

it('captures code mode admission, retained results, denied calls, limits and guest errors', async () => {
  const report = []
  for (const code of ['return 42', 'oversize', 'fail', '💡'.repeat(4), 'approval']) report.push(await sample(code))
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
