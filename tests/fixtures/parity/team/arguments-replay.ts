import {
  emptyObject, messageContent, parseMessageTool, parseWaitTool,
} from '../../../../packages/core/src/agent/team/common.ts'

export interface ArgStep { op: 'message' | 'wait' | 'list' | 'content'; input: unknown; max?: number }

export function argumentSchedule(seed: number): ArgStep[] {
  const target = seed % 2 === 0 ? 'alpha' : 'omega'
  return [
    { op: 'message', input: { target, message: ' Check ' } },
    { op: 'message', input: { target: ' bad', message: 'Check' } },
    { op: 'message', input: { target, message: ' ', extra: true } },
    { op: 'wait', input: { targets: [target, 'peer'], timeoutMs: -1 } },
    { op: 'wait', input: { targets: [target, target] } },
    { op: 'wait', input: { targets: [target], timeoutMs: '10' } },
    { op: 'list', input: {} }, { op: 'list', input: { targets: [target] } },
    { op: 'content', input: '🔬', max: 6 },
    { op: 'content', input: '🔬', max: 5 },
    { op: 'content', input: [{ type: 'text', text: 'Finding' }], max: 100 },
    { op: 'content', input: [], max: 100 },
  ]
}

export function replayArguments(steps: readonly ArgStep[]): unknown[] {
  return steps.map(({ op, input, max }) => {
    try {
      switch (op) {
        case 'message': return { value: parseMessageTool(input) }
        case 'wait': return { value: parseWaitTool(input) }
        case 'list': return { value: emptyObject(input, 'list_agents') }
        case 'content': return { value: messageContent(input as Parameters<typeof messageContent>[0], max!) }
      }
    } catch (error) {
      const { name, message } = error as Error
      return { error: { name, message } }
    }
  })
}
