import { History, runTurn, ToolRegistry, defineTool } from '../../../../packages/core/src/agent-public.ts'
import {
  createTextMessage, ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk,
} from '../../../../packages/core/src/index.ts'

export const scenarios = ['forced', 'retry error', 'retry empty', 'structured'] as const

export async function replayFinal(scenario: typeof scenarios[number]) {
  const requests: unknown[] = []
  const errors: string[] = []
  let result: unknown
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new class extends ModelAdapter {
    override async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
      const round = requests.length
      requests.push({ choice: request.toolChoice ?? null, output: request.outputFormat?.type ?? null,
        last: request.messages.at(-1)?.source.kind ?? null })
      if (scenario !== 'structured' && round === 0) {
        yield { type: 'block-end', index: 0, block: {
          type: 'tool-call', id: ToolCallId('inspect'), name: 'inspect', arguments: '{}',
        } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else if (scenario === 'retry error' && round === 1) {
        yield { type: 'finish', reason: { kind: 'error', failure: { code: 'TRANSPORT', message: 'retry' } } }
      } else {
        if (scenario !== 'retry empty' || round > 1) {
          const text = scenario === 'structured' ? '{"answer":42}' : '42'
          yield { type: 'block-end', index: 0, block: { type: 'text', text } }
        }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }
  })
  const tools = new ToolRegistry()
  tools.register(defineTool({ name: 'inspect', description: 'Inspect the evidence.',
    parameters: { type: 'object' }, execute: () => ({ answer: 42 }) }))
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('Find the answer.') })
  for await (const event of runTurn({
    registry, tools, history, config: { provider: 'fixture', model: 'gpt-6-luna' },
    bounds: { maxSteps: 1, onExhausted: 'force-final-answer' },
    ...(scenario === 'structured' ? { outputFormat: { type: 'json_schema' as const, name: 'answer',
      schema: { type: 'object' } } } : {}),
    hooks: { onRequestError({ failure }) { errors.push(failure.code); return 'retry' } },
  })) if (event.type === 'turn-end') {
    result = { reason: event.outcome.reason, text: event.outcome.text }
  }
  return { scenario, requests, errors, result }
}
