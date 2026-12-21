import { ToolRegistry, defineTool, History, runAgent } from '../../../../packages/core/src/agent-public.ts'
import {
  createTextMessage, ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from '../../../../packages/core/src/index.ts'
import { UNCHANGED_ANSWER_MARKER } from '../../../../packages/core/src/agent/mode/run-agent.ts'

function toolRound(id: string, name: string, args: unknown): StreamChunk[] {
  return [
    { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId(id), name, arguments: JSON.stringify(args) } },
    { type: 'usage', usage: { inputTokens: 10, outputTokens: 4, totalTokens: 14 } },
    { type: 'finish', reason: { kind: 'tool-calls' } },
  ]
}

function textRound(text: string): StreamChunk[] {
  return [
    { type: 'text-delta', index: 0, text },
    { type: 'block-end', index: 0, block: { type: 'text', text } },
    { type: 'usage', usage: { inputTokens: 10, outputTokens: 4, totalTokens: 14 } },
    { type: 'finish', reason: { kind: 'stop' } },
  ]
}

export const cases = [
  { name: 'add then answer', mode: 'basic', maxTurns: 3,
    rounds: [toolRound('call_1', 'add', { a: 17, b: 25 }), textRound('RESULT=42')] },
  { name: 'submit and retain a draft', mode: 'deep', maxTurns: 5,
    rounds: [toolRound('call_1', 'add', { a: 17, b: 25 }), textRound('RESULT=42'),
      toolRound('check_1', 'submit_result', { summary: 'Checked the sum', evidence: ['Tool returned 42'] }),
      textRound(UNCHANGED_ANSWER_MARKER)] },
  { name: 'stop at the step limit', mode: 'basic', maxTurns: 1,
    rounds: [toolRound('call_1', 'add', { a: 17, b: 25 })] },
] as const

export async function replayAgentLoop(test: typeof cases[number]) {
  const requests: unknown[] = []
  const events: unknown[] = []
  const calls: unknown[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    async * stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
      const round = test.rounds[requests.length]
      if (round === undefined) throw new Error('Unexpected model round')
      // Serialize the provider-neutral body, excluding host control ports.
      const { signal: _signal, ...body } = request
      requests.push(body)
      yield* round
    }
  })
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'add', description: 'Add two integers.',
    parameters: { type: 'object', properties: { a: { type: 'integer' }, b: { type: 'integer' } }, required: ['a', 'b'] },
    execute(input) {
      calls.push(input)
      const { a, b } = input as { a: number; b: number }
      return { sum: a + b }
    },
  }))
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Use add to add 17 and 25.') })
  for await (const event of runAgent({
    registry, tools, history, config: { provider: 'fixture', model: 'gpt-6-luna' }, mode: test.mode,
    maxTurns: test.maxTurns, system: 'Give the answer as RESULT=<sum>.', bounds: { onExhausted: 'stop' },
  })) events.push(event)
  return normalizeRecording({ ...test, requests, calls, events })
}

function normalizeRecording(recording: unknown): unknown {
  const ids = new Map<string, string>()
  return JSON.parse(JSON.stringify(recording, (key, value: unknown) => {
    if (key === 'at') return '<timestamp>'
    if (typeof value !== 'string') return value
    const trace = key === 'traceId' || key === 'spanId' || key === 'parentSpanId'
    const uuid = /^(?:[a-f0-9]{8}-)(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/
    if (!trace && !(key.toLowerCase().endsWith('id') && uuid.test(value))) return value
    let id = ids.get(value)
    if (id === undefined) {
      id = `<id-${ids.size + 1}>`
      ids.set(value, id)
    }
    return id
  }))
}
