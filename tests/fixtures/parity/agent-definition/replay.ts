import { defineAgent, cloneAgent } from '../../../../packages/core/src/agent/define/definition.ts'
import { buildTraceTree } from '../../../../packages/core/src/agent/trace/trace.ts'
import { captureContextSections, defineContextSection } from '../../../../packages/core/src/agent/context/section.ts'
import { LifecycleRegistry, LifecycleScope } from '../../../../packages/core/src/agent/hooks/registry.ts'
import { ContextSectionRuntime } from '../../../../packages/core/src/agent/context/section.ts'
import { History } from '../../../../packages/core/src/agent/history/history.ts'

const trace = (spanId: string, parentSpanId: string | null) => ({ traceId: 'trace', spanId, parentSpanId })
export const traceEvents = [
  { type: 'span-start', trace: trace('root', null), kind: 'invoke_agent', name: 'root', at: '2026-01-01T00:00:00Z' },
  { type: 'span-start', trace: trace('child', 'root'), kind: 'chat', name: 'child', at: '2026-01-01T00:00:00.012Z' },
  { type: 'span-end', trace: trace('child', 'root'), status: 'success', at: '2026-01-01T00:00:00.042Z', output: { ok: true } },
  { type: 'span-end', trace: trace('root', null), status: 'success', at: '2026-01-01T00:00:01Z' },
] as unknown as Parameters<typeof buildTraceTree>[0]

function fault(invoke: () => unknown) {
  try { return invoke() }
  catch (value) {
    const error = value as Error & { code?: string }
    return { name: error.name, message: error.message, code: error.code }
  }
}

export async function replay(): Promise<Record<string, unknown>> {
  const first = defineAgent({ id: 'test', instructions: 'Keep exact spacing. ', model: 'gpt-6-luna' })
  const second = cloneAgent(first, { id: 'cloned', maxTurns: 3 })
  const history = new History()
  const states = [{ revision: 'a', text: 'First' }, { revision: 'a', text: 'Ignored' },
    { revision: 'b', text: 'Second' }, undefined, undefined]
  const notes = defineContextSection({ id: 'notes', resolve: ({ step }) => states[step] })
  const context = new ContextSectionRuntime({ history, sections: [notes] })
  const controller = new AbortController()
  const surface = []
  for (const step of states.keys()) {
    await context.reconcile(step, [], controller.signal)
    surface.push(history.messages().map(message => message.content))
  }
  const emissions: string[] = []
  const scope = new LifecycleScope(new LifecycleRegistry({
    PreToolUse: [
      { matcher: 'read|list', handler: () => ({ decision: 'allow', systemMessage: 'allowed' }) },
      { matcher: /^read$/, handler: () => ({ decision: 'deny', reason: 'policy', systemMessage: 'denied' }) },
      { matcher: 'other', handler: () => { throw new Error('unexpected hook') } },
    ],
  }), {}, controller.signal, { emit: event => { emissions.push(event.message) } })
  const hook = await scope.fire('PreToolUse', { toolName: 'read', toolCallId: 'call', rawArguments: '{}', args: {} } as Parameters<typeof scope.fire<'PreToolUse'>>[1])
  return {
    definition: { id: second.id, name: second.name, instructions: second.instructions, provider: second.provider,
      model: second.model, maxTurns: second.maxTurns, maxToolCalls: second.maxToolCalls, mode: second.mode },
    invalidDefinition: fault(() => defineAgent({ id: '9bad', instructions: 'hi', model: 'gpt-6-luna' })),
    duplicateContext: fault(() => captureContextSections([notes, notes])),
    surface,
    trace: buildTraceTree(traceEvents),
    hook,
    emissions,
  }
}
