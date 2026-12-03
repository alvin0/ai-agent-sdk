import { ModelAdapter, ToolCallId, type AgentRuntimeOptions, type GenerateOptions,
  type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { log } from './record.ts'

export const program = (code: string) => ({ name: 'run_code', args: { code } })
type Action = { name: string, args: object } | string
export type Step = (round: number, names: string[], history: string,
  messages: GenerateOptions['messages']) => Action
export class Script extends ModelAdapter {
  round = 0
  constructor(id: string, step: Step) { super(); this.id = id; this.step = step }
  readonly id: string
  readonly step: Step
  override async *stream(req: GenerateOptions): AsyncGenerator<StreamChunk> {
    const names = (req.tools ?? []).map(t => t.name)
    log(this.id, 'request', { names, tools: req.tools, messages: req.messages, system: req.system })
    const action = this.step(++this.round, names, JSON.stringify(req.messages), req.messages)
    const block = typeof action === 'string' ? { type: 'text' as const, text: action } :
      { type: 'tool-call' as const, arguments: JSON.stringify(action.args), name: action.name,
        id: ToolCallId('call-' + this.round) }
    yield { type: 'block-end', index: 0, block }
    yield { type: 'usage', usage: { inputTokens: 10, cacheReadTokens: 0, outputTokens: 2, totalTokens: 12 } }
    yield { type: 'finish', reason: { kind: typeof action === 'string' ? 'stop' : 'tool-calls' } }
  }
}
export function plugins(adapter: Script): AgentRuntimeOptions['providers'] {
  return [{ kind: 'model-provider-plugin', apiVersion: 1, id: 'fixture', displayName: 'Scripted',
    routes: ['fixture'], setup(r) { r.registerAdapter(['fixture'], adapter) } }]
}
