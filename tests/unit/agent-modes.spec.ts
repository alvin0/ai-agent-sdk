import { describe, expect, it } from 'vitest'
import { History } from '@alvin0/ai-agent-sdk-core/agent'
import { runAgent, UNCHANGED_ANSWER_MARKER, type AgentRunEvent } from '@alvin0/ai-agent-sdk-core/agent'
import { createUserInputBroker } from '@alvin0/ai-agent-sdk-core/agent'
import { defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import { ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions } from '@alvin0/ai-agent-sdk-core'
import type { ResolvedModelInfo } from '@alvin0/ai-agent-sdk-core'
import { createTextMessage, createUserMessage } from '@alvin0/ai-agent-sdk-core'
import { ReasoningEffortId, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import type { StreamChunk } from '@alvin0/ai-agent-sdk-core'

class ScriptedAdapter extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  constructor(private readonly rounds: readonly (readonly StreamChunk[])[]) { super() }
  async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
    this.requests.push(options)
    for (const chunk of this.rounds[this.requests.length - 1] ?? []) yield chunk
  }
  override resolveModel(provider: string, model: string): Promise<ResolvedModelInfo> {
    if (model === 'effort-model') {
      return Promise.resolve({ provider, id: model, name: model, reasoning: {
        efforts: ['medium', 'high', 'max'].map(id => ({ id: ReasoningEffortId(id), name: id })),
        defaultEffort: ReasoningEffortId('medium'),
      } })
    }
    if (provider === 'codex' && model === 'gpt-5.6-luna') {
      const medium = ReasoningEffortId('medium')
      return Promise.resolve({
        provider, id: model, name: model,
        reasoning: { efforts: [{ id: medium, name: 'medium' }], defaultEffort: medium },
      })
    }
    return Promise.resolve({ provider, id: model, name: model })
  }
}

function toolRound(id: string, name: string, args: unknown): StreamChunk[] {
  return toolBatch([{ id, name, args }])
}

function toolBatch(calls: readonly { id: string; name: string; args: unknown }[]): StreamChunk[] {
  return [
    ...calls.map((call, index): StreamChunk => ({
      type: 'block-end', index,
      block: { type: 'tool-call', id: ToolCallId(call.id), name: call.name, arguments: JSON.stringify(call.args) },
    })),
    { type: 'finish', reason: { kind: 'tool-calls' } },
  ]
}

function textRound(text: string): StreamChunk[] {
  return [
    { type: 'text-delta', index: 0, text },
    { type: 'block-end', index: 0, block: { type: 'text', text } },
    { type: 'finish', reason: { kind: 'stop' } },
  ]
}

function setup(rounds: readonly (readonly StreamChunk[])[]) {
  const adapter = new ScriptedAdapter(rounds)
  const registry = new ModelRegistry()
  registry.registerAdapter(['test'], adapter)
  const history = new History()
  history.append({ kind: 'user', message: createTextMessage('finish the task') })
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'echo', description: 'Echo a value.', parameters: { type: 'object' },
    execute: value => value as Record<string, string>,
  }))
  return { adapter, registry, history, tools }
}

async function collect(options: Parameters<typeof runAgent>[0]): Promise<AgentRunEvent[]> {
  const events: AgentRunEvent[] = []
  for await (const event of runAgent(options)) events.push(event)
  return events
}

describe('agent modes', () => {
  it.each(['basic', 'deep'] as const)('reserves a split control marker in %s mode before any self-check', async mode => {
    const half = 14
    const marker = UNCHANGED_ANSWER_MARKER
    const state = setup([[
      { type: 'text-delta', index: 0, text: marker.slice(0, half) },
      { type: 'block-end', index: 0, block: { type: 'text', text: marker.slice(0, half) } },
      { type: 'text-delta', index: 1, text: marker.slice(half) },
      { type: 'block-end', index: 1, block: { type: 'text', text: marker.slice(half) } },
      { type: 'finish', reason: { kind: 'stop' } },
    ]])
    const events = await collect({ mode, registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history, maxTurns: 1 })
    expect(events.filter(event => event.type === 'text-delta').map(event => event.text).join('')).toBe('')
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false, text: '' } })
    expect(JSON.stringify(state.history.messages())).not.toContain(marker)
  })

  it('keeps a draft when the accepted marker is split across text blocks', async () => {
    const marker = UNCHANGED_ANSWER_MARKER
    const state = setup([textRound('Draft.'), toolRound('s', 'submit_result', { summary: 'Checked', evidence: [] }), [
      { type: 'text-delta', index: 0, text: marker.slice(0, 14) },
      { type: 'block-end', index: 0, block: { type: 'text', text: marker.slice(0, 14) } },
      { type: 'text-delta', index: 1, text: marker.slice(14) },
      { type: 'block-end', index: 1, block: { type: 'text', text: marker.slice(14) } },
      { type: 'finish', reason: { kind: 'stop' } },
    ]])
    const events = await collect({ mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: true, text: 'Draft.' } })
    expect(events.filter(event => event.type === 'text-delta').map(event => event.text).join('')).toBe('Draft.')
    expect(events.some(event => event.type === 'assistant-replacement')).toBe(true)
  })

  it.each(([[], textRound('   '), [{ type: 'block-end', index: 0, block: { type: 'reasoning', text: 'thinking' } }, { type: 'finish', reason: { kind: 'stop' } }]] as StreamChunk[][]).map(round => ({ round })))
    ('does not complete basic mode with no usable answer (%#)', async ({ round }) => {
      const state = setup([round])
      const events = await collect({ registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history })
      expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false } })
      expect(state.history.messages().every(message => message.content.length > 0)).toBe(true)
    })

  it.each([false, true])('rejects a submit_result batch consistently (duplicate=%s)', async duplicate => {
    const submission = { summary: 'Checked', evidence: [] }
    const state = setup([toolBatch([
      { id: 's1', name: 'submit_result', args: submission },
      duplicate ? { id: 's2', name: 'submit_result', args: submission } : { id: 'work', name: 'echo', args: {} },
    ]), textRound(UNCHANGED_ANSWER_MARKER)])
    const events = await collect({ mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history, tools: state.tools, maxTurns: 2 })
    const results = events.filter(event => event.type === 'tool-result' && event.call.toolName === 'submit_result')
    expect(results).toHaveLength(duplicate ? 2 : 1)
    for (const result of results) expect(result).toMatchObject({ result: { value: { accepted: false } } })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false, text: '' } })
  })

  it.each(["basic", "deep"] as const)('records a pre-aborted %s run as interrupted', async mode => {
    const state = setup([textRound('draft')])
    const controller = new AbortController()
    controller.abort()
    const events = await collect({ mode, registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history, signal: controller.signal })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false, reason: { kind: 'aborted' } } })
    expect(JSON.stringify(state.history.messages())).toContain('turn-interrupted')
  })

  it('requires another self-check after steering invalidates an accepted submission', async () => {
    const state = setup([toolRound('s', 'submit_result', { summary: 'Checked', evidence: [] }), textRound('Old answer.'), textRound('New answer.')])
    let changed = false
    const events = await collect({ mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history, maxTurns: 3,
      hooks: { onTurnEnd: () => {
        if (!changed) { changed = true; state.history.append({ kind: 'user', message: createTextMessage('New request') }) }
      } },
    })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false, text: 'New answer.' } })
    expect(events.at(-1)).not.toHaveProperty('outcome.completion')
  })

  it('explains input invalidation without claiming substantive tool work', async () => {
    const state = setup([toolRound('s1', 'submit_result', { summary: 'Checked', evidence: [] }), textRound('Old answer.'), textRound('New answer.'),
      toolRound('s2', 'submit_result', { summary: 'Checked new request', evidence: [] }), textRound('New answer.')])
    let changed = false
    await collect({ mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history, maxTurns: 5,
      hooks: { onTurnEnd: () => {
        if (!changed) { changed = true; state.history.append({ kind: 'user', message: createTextMessage('New request') }) }
      } },
    })
    const notice = state.history.messages().flatMap(message => message.source.kind === 'app' && message.source.producer === 'deep-mode-self-check'
      ? message.content.flatMap(block => block.type === 'text' ? [block.text] : []) : []).join('\n')
    expect(notice).toContain('a new user request or delegated task arrived')
    expect(notice).not.toContain('you called another substantive tool')
  })

  it('reads managed-team coordination without invalidating an accepted self-check', async () => {
    const state = setup([toolRound('s', 'submit_result', { summary: 'Checked', evidence: [] }), textRound('SYNTHESIS'), textRound('SYNTHESIS')])
    let notified = false
    const events = await collect({ mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history,
      hooks: { onTurnEnd: () => {
        if (!notified) {
          notified = true
          state.history.append({ kind: 'user', message: createUserMessage({ source: { kind: 'app', producer: 'managed-team' }, content: [{ type: 'text', text: 'All outstanding managed workers have settled.' }] }) })
        }
      } },
    })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: true, text: 'SYNTHESIS' } })
    expect(state.adapter.requests).toHaveLength(3)
    expect(state.history.messages().some(message => message.source.kind === 'app' && message.source.producer === 'deep-mode-self-check')).toBe(false)
  })

  it('resolves the HIL question and records interruption on Stop', async () => {
    const state = setup([toolRound('ask', 'request_user_input', { questions: [{
      id: 'choice', header: 'Choice', question: 'Which one?',
      options: [{ label: 'A', description: 'Use A.' }, { label: 'B', description: 'Use B.' }],
    }] })])
    const controller = new AbortController()
    const events: AgentRunEvent[] = []
    for await (const event of runAgent({ mode: 'deep-human-in-loop', userInput: createUserInputBroker(),
      registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history, signal: controller.signal })) {
      events.push(event)
      if (event.type === 'user-input-request') controller.abort()
    }
    expect(events.filter(event => event.type === 'user-input-response')).toMatchObject([{ response: 'abort' }])
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false, reason: { kind: 'aborted' } } })
    expect(JSON.stringify(state.history.messages())).toContain('turn-interrupted')
  })

  it('does not return a previous raw marker when the next model round errors without a message', async () => {
    const state = setup([textRound('Draft.'), toolRound('s', 'submit_result', { summary: 'Checked', evidence: [] }), textRound(UNCHANGED_ANSWER_MARKER),
      [{ type: 'finish', reason: { kind: 'error', failure: { code: 'UNAVAILABLE', message: 'down' } } }]])
    let repeat = true
    const events = await collect({ mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' }, history: state.history,
      hooks: { onTurnEnd: context => {
        if (context.outcome.text === 'Draft.' && context.snapshot.entries.some(entry => entry.event.kind === 'tool-result') && repeat) {
          repeat = false
          state.history.append({ kind: 'user', message: createUserMessage({ source: { kind: 'app', producer: 'notice' }, content: [{ type: 'text', text: 'Continue' }] }) })
        }
      } },
    })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false, text: 'Draft.', reason: { kind: 'error' } } })
    expect(JSON.stringify(events.filter(event => event.type === 'turn-end' || event.type === 'agent-end'))).not.toContain(UNCHANGED_ANSWER_MARKER)
  })

  it('does not keep a draft when an async turn-end hook appends a newer user request', async () => {
    const state = setup([
      textRound('Long original answer.'),
      toolRound('submit', 'submit_result', { summary: 'Checked.', evidence: ['reviewed'] }),
      textRound(UNCHANGED_ANSWER_MARKER),
      textRound('Two sentences. As requested.'),
    ])
    let appended = false
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 8,
      hooks: { onTurnEnd: async () => {
        if (appended) return
        appended = true
        await Promise.resolve()
        state.history.append({ kind: 'user', message: createTextMessage('Answer in two sentences.') })
      } },
    })
    expect(JSON.stringify(state.adapter.requests[2]?.messages)).not.toContain('reply with exactly')
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: true, text: 'Two sentences. As requested.',
    } })
  })

  it('bounds differently worded self-check claims after a submission was invalidated', async () => {
    const state = setup([
      toolRound('submit', 'submit_result', { summary: 'Done.', evidence: ['sources inspected'] }),
      toolRound('later', 'echo', { message: 'Report delivered after submission.' }),
      textRound('The self-check was already accepted.'),
      textRound('All checks passed previously.'),
      textRound('There is nothing else to verify.'),
      textRound('This unnecessary paid round must not run.'),
    ])
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 'auto' })
    expect(state.adapter.requests).toHaveLength(5)
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: false } })
  })

  it('explains invalidated submissions and lets the model resubmit after reviewing later work', async () => {
    const state = setup([
      toolRound('submit', 'submit_result', { summary: 'Done.', evidence: ['sources inspected'] }),
      toolRound('later', 'echo', { message: 'New evidence.' }),
      textRound('I already submitted.'),
      toolRound('resubmit', 'submit_result', { summary: 'Reviewed again.', evidence: ['new evidence reviewed'] }),
      textRound('Final verified report.'),
    ])
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 'auto' })
    expect(JSON.stringify(state.adapter.requests[3]?.messages)).toContain('previously accepted submission is no longer current')
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { completed: true, text: 'Final verified report.' } })
  })

  it.each(['basic', 'deep'] as const)('auto completes %s work beyond the old lead ceiling', async mode => {
    const state = setup([
      ...Array.from({ length: 70 }, (_, i) => toolRound(`inspect-${i}`, 'echo', { page: i })),
      ...(mode === 'deep' ? [
        textRound('Preliminary findings; verification still required.'),
        toolRound('submit', 'submit_result', { summary: 'Reviewed all pages.', evidence: ['70 pages inspected'] }),
      ] : []),
      textRound('Final report: all 70 pages reviewed.'),
    ])
    const events = await collect({ mode, registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 'auto', bounds: { onExhausted: 'continue' } })
    expect(events[0]).toMatchObject({ type: 'agent-start', maxTurns: 'auto' })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: true, reason: { kind: 'completed' }, text: 'Final report: all 70 pages reviewed.',
      steps: mode === 'deep' ? 73 : 71,
    } })
    expect(state.adapter.requests.every(request => request.toolChoice !== 'none')).toBe(true)
    expect(JSON.stringify(state.history.messages())).not.toContain('work steps remain')
    expect(JSON.parse(JSON.stringify(events[0]))).toMatchObject({ maxTurns: 'auto' })
  })

  it('auto retains loop detection instead of repeating tools forever', async () => {
    const state = setup([
      ...Array.from({ length: 4 }, (_, i) => toolRound(`repeat-${i}`, 'count-repeat', { page: 1 })),
      textRound('Blocked: repeated source returns no new evidence.'),
    ])
    let executions = 0
    state.tools.register(defineTool({
      name: 'count-repeat', description: 'Count actual dispatches.', parameters: { type: 'object' },
      execute: () => ({ execution: ++executions }),
    }))
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 'auto',
      bounds: { onExhausted: 'continue', repeatToolWarningAt: 2, repeatToolLimit: 3, toolCycleLimit: 10 } })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: false, reason: { kind: 'budget-exhausted', budget: 'repeated-tool-call', forcedFinalAnswer: true },
    } })
    // One finalize request follows the forced answer: deep mode may still
    // confirm it, and the turn ends as the repeat guard stopped it.
    expect(state.adapter.requests).toHaveLength(6)
    expect(state.adapter.requests[3]?.toolChoice).not.toBe('none') // One ordinary replan.
    expect(state.adapter.requests[4]?.toolChoice).toBe('none') // The next repeat still stops.
    const results = state.history.entries()
      .filter(entry => entry.event.kind === 'tool-result')
      .map(entry => entry.event.kind === 'tool-result' ? entry.event.result : undefined)
    expect(results).toHaveLength(4)
    expect(results.filter(result => result?.meta?.['recovered'] === true)).toHaveLength(2)
    expect(executions).toBe(2)
  })

  it('auto still honors an explicit tool-call wall and returns a bounded report', async () => {
    const state = setup([toolRound('a', 'echo', { n: 1 }), toolRound('b', 'echo', { n: 2 }), textRound('Partial report.')])
    const events = await collect({ mode: 'basic', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 'auto', bounds: { maxToolCalls: 1 } })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      reason: { kind: 'budget-exhausted', budget: 'tool-calls', forcedFinalAnswer: true }, text: 'Partial report.',
    } })
    expect(state.adapter.requests).toHaveLength(3)
    expect(state.adapter.requests.at(-1)?.toolChoice).toBe('none')
  })

  it.each(['tokens', 'abort'] as const)('auto stops without another call on %s', async limit => {
    const state = setup([[
      ...toolRound('inspect', 'echo', { page: 1 }).slice(0, -1),
      { type: 'usage', usage: { inputTokens: 8, outputTokens: 2, totalTokens: 10 } },
      { type: 'finish', reason: { kind: 'tool-calls' } },
    ], textRound('Must not be called.')])
    const controller = new AbortController()
    if (limit === 'abort') {
      state.tools = new ToolRegistry()
      state.tools.register(defineTool({ name: 'echo', description: 'Stop.',
        parameters: { type: 'object' }, execute: () => { controller.abort(); return {} } }))
    }
    const events = await collect({ mode: 'basic', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 'auto', signal: controller.signal,
      bounds: { onExhausted: 'continue', ...(limit === 'tokens' ? { maxTotalTokens: 10 } : {}) } })
    expect(state.adapter.requests).toHaveLength(1)
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: false, reason: limit === 'tokens' ? { kind: 'budget-exhausted', budget: 'tokens' } : { kind: 'aborted' },
    } })
  })

  it.each([false, true])('keeps an accepted submission across a progress-only update (same batch=%s)', async sameBatch => {
    const submit = { id: 'submit', name: 'submit_result', args: { summary: 'Reconciled.', evidence: ['340 USD verified'] } }
    const progress = { id: 'plan', name: 'report_progress', args: { done: true } }
    const state = setup([
      ...(sameBatch ? [toolBatch([submit, progress])] : [toolBatch([submit]), toolBatch([progress])]),
      textRound('Verified total: 340 USD. Plan reconciled.'),
    ])
    state.tools.register(defineTool({
      name: 'report_progress', description: 'Publish progress only.', parameters: { type: 'object' },
      completionExempt: true, execute: () => ({ published: true }),
    }))
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 8,
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' && end.outcome.completed).toBe(true)
    expect(state.adapter.requests).toHaveLength(sameBatch ? 2 : 3)
    expect(end?.type === 'agent-end' && end.outcome.text).toContain('340 USD')
  })

  it('still invalidates completion for new work even when the tool is budget-exempt', async () => {
    const state = setup([
      toolRound('submit', 'submit_result', { summary: 'Done.', evidence: ['checked'] }),
      toolRound('work', 'new_evidence', {}),
      textRound('Unverified new result.'),
    ])
    state.tools.register(defineTool({
      name: 'new_evidence', description: 'Read new evidence.', parameters: { type: 'object' },
      budgetExempt: true, execute: () => ({ changed: true }),
    }))
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 3,
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' && end.outcome.completed).toBe(false)
  })

  it('does not claim completion when the final report fails after an accepted submission', async () => {
    const state = setup([
      toolRound('submit', 'submit_result', { summary: 'Checks passed.', evidence: ['test output'] }),
      [{ type: 'finish', reason: { kind: 'error', failure: { code: 'UNAVAILABLE', message: 'report failed' } } }],
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 1, bounds: { onExhausted: 'continue' },
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' && end.outcome.completed).toBe(false)
    expect(end?.type === 'agent-end' && end.outcome.reason.kind).toBe('error')
  })

  it.each(['medium', 'high', 'max'])('writes a report after submission on the last step (%s)', async (effort) => {
    const state = setup([
      toolRound('submit-last', 'submit_result', {
        summary: 'Analysis checked.', evidence: ['Reconciled source totals'],
      }),
      textRound('Final report: totals reconcile; future figures are unavailable.'),
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'effort-model', reasoningEffort: ReasoningEffortId(effort) },
      maxTurns: 1, bounds: { onExhausted: 'continue' },
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' && end.outcome.text).toContain('Final report:')
    expect(end?.type === 'agent-end' && end.outcome.completed).toBe(true)
    expect(state.adapter.requests).toHaveLength(2)
    expect(state.adapter.requests[1]?.reasoningEffort).toBe(effort)
    expect(state.adapter.requests[1]?.toolChoice).toBe('none')
  })

  it('lets a deep run submit after the tool budget is spent', async () => {
    // A budget that can block submit_result leaves a deep run with no legal way
    // to finish: it has done the work and cannot say so.
    const state = setup([
      toolRound('work-1', 'echo', { value: 'a' }),
      toolRound('submit-1', 'submit_result', {
        summary: 'Objective met.', evidence: ['echo returned a'],
      }),
      textRound('Here is the final answer.'),
    ])

    const events = await collect({
      mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 6, bounds: { maxToolCalls: 1 },
    })

    const end = events.at(-1)
    expect(end?.type === 'agent-end' && end.outcome.completed).toBe(true)
    expect(end?.type === 'agent-end' && end.outcome.completion).toMatchObject({
      summary: 'Objective met.',
    })
    // The submission spent none of the budget either: one work call did.
    expect(end?.type === 'agent-end' && end.outcome.toolCalls).toBe(1)
  })

  it('lets a blocked run ask the user after the tool budget is spent', async () => {
    const broker = createUserInputBroker()
    const state = setup([
      toolRound('work-1', 'echo', { value: 'a' }),
      toolRound('ask-1', 'request_user_input', {
        questions: [{
          id: 'q1', header: 'Which', question: 'Which one?',
          options: [{ label: 'A', description: 'first' }, { label: 'B', description: 'second' }],
        }],
      }),
      textRound('Understood.'),
    ])
    broker.onRequest((request) => {
      broker.resolve(request.requestId, { answers: { q1: { answers: ['A'] } } })
    })

    const events = await collect({
      mode: 'deep-human-in-loop', registry: state.registry, history: state.history,
      tools: state.tools, userInput: broker, config: { provider: 'test', model: 'm' },
      maxTurns: 6, bounds: { maxToolCalls: 1 },
    })

    expect(events.some(event => event.type === 'user-input-response')).toBe(true)
  })

  it('uses the caller-selected model without adding an implicit provider or effort', async () => {
    const adapter = new ScriptedAdapter([textRound('default response')])
    const registry = new ModelRegistry()
    registry.registerAdapter(['selected'], adapter)
    const history = new History()
    history.append({ kind: 'user', message: createTextMessage('use selected model') })

    const events = await collect({ mode: 'basic', registry, history, maxTurns: 1,
      config: { provider: 'selected', model: 'chosen' } })

    expect(adapter.requests[0]).toMatchObject({ provider: 'selected', model: 'chosen' })
    expect(adapter.requests[0]).not.toHaveProperty('reasoningEffort')
    expect(events.at(-1)?.type).toBe('agent-end')
  })

  it('basic uses tools proactively and reserves a final response after maxTurns', async () => {
    const state = setup([
      toolRound('echo-1', 'echo', { value: 'observed' }),
      textRound('Best result from the gathered evidence.'),
    ])
    const events = await collect({
      mode: 'basic', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 1,
    })

    const end = events.at(-1)
    expect(end?.type).toBe('agent-end')
    if (end?.type !== 'agent-end') return
    expect(end.outcome).toMatchObject({
      mode: 'basic', text: 'Best result from the gathered evidence.', steps: 2,
      reason: { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: true },
    })
    expect(state.adapter.requests).toHaveLength(2)
    expect(state.adapter.requests[1]?.toolChoice).toBe('none')
    expect(state.adapter.requests[0]?.system).toContain('Use available tools proactively')
  })

  it('deep rejects a prose-only draft, self-checks, submits evidence, then answers', async () => {
    const state = setup([
      textRound('A plausible draft.'),
      toolRound('complete-1', 'submit_result', {
        summary: 'Objective satisfied', evidence: ['Compared the output with the requested constraint'],
      }),
      textRound('Verified final answer.'),
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 4,
    })

    const end = events.at(-1)
    expect(end?.type).toBe('agent-end')
    if (end?.type !== 'agent-end') return
    expect(end.outcome).toMatchObject({
      mode: 'deep', completed: true, text: 'Verified final answer.',
      completion: { summary: 'Objective satisfied' },
    })
    expect(state.adapter.requests).toHaveLength(3)
    expect(state.adapter.requests[0]?.tools?.map(tool => tool.name)).toEqual(['echo', 'submit_result'])
    const reminder = state.adapter.requests[1]?.messages.flatMap(message => message.content)
      .find(block => block.type === 'text' && block.text.includes('Self-check required'))
    expect(reminder).toBeDefined()
  })

  it.each([false, true])('keeps the earlier answer without streaming the control reply (fragmented=%s)', async fragmented => {
    const hookAnswers: string[] = []
    const state = setup([
      textRound('A complete answer, already checked in spirit.'),
      toolRound('submit', 'submit_result', {
        summary: 'Nothing new since the answer above.', evidence: ['reviewed the answer against the objective'],
      }),
      fragmented ? [
        ...['  <<deep', '-mode:answer-', 'unchanged>>\n'].map((text): StreamChunk => ({ type: 'text-delta', index: 0, text })),
        { type: 'block-end', index: 0, block: { type: 'text', text: `  ${UNCHANGED_ANSWER_MARKER}\n` } },
        { type: 'finish', reason: { kind: 'stop' } },
      ] : textRound(UNCHANGED_ANSWER_MARKER),
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 4,
      hooks: { onTurnEnd: context => { hookAnswers.push(context.outcome.text) } },
    })

    const end = events.at(-1)
    expect(end?.type).toBe('agent-end')
    if (end?.type !== 'agent-end') return
    // The marker is not itself an answer: the earlier one is recovered.
    expect(end.outcome).toMatchObject({
      completed: true, text: 'A complete answer, already checked in spirit.',
      completion: { summary: 'Nothing new since the answer above.' },
    })
    expect(events.findLast(event => event.type === 'turn-end')).toMatchObject({
      outcome: { text: 'A complete answer, already checked in spirit.' },
    })
    expect(hookAnswers.at(-1)).toBe('A complete answer, already checked in spirit.')
    expect(events.filter(event => event.type === 'text-delta' || event.type === 'text-end')
      .some(event => 'text' in event && event.text.includes(UNCHANGED_ANSWER_MARKER))).toBe(false)
    expect(events.findLast(event => event.type === 'assistant-message')).toMatchObject({
      message: { content: [{ type: 'text', text: 'A complete answer, already checked in spirit.' }] },
    })
    // No content event describes the control reply, whatever its type. Only
    // the submit_result result, whose instruction offers the marker, may name
    // it — and trace spans, which record the real model exchange for audit and
    // must not be rewritten.
    const leaking = events
      .filter(event => !(event.type === 'tool-result' && event.call.toolName === 'submit_result'))
      .filter(event => event.type !== 'span-start' && event.type !== 'span-end')
      .filter(event => JSON.stringify(event).includes(UNCHANGED_ANSWER_MARKER)).map(event => event.type)
    expect(leaking).toEqual([])
    // One stand-in identity, live and stored: the message event, the text event
    // describing it, and the surfaced history entry are the same message.
    const keptMessage = events.findLast(event => event.type === 'assistant-message')
    const keptText = events.findLast(event => event.type === 'assistant-text')
    const keptId = keptMessage?.type === 'assistant-message' ? keptMessage.message.id : undefined
    expect(keptText).toMatchObject({ messageId: keptId, text: 'A complete answer, already checked in spirit.' })
    expect(state.history.messages().filter(message => message.role === 'assistant').at(-1)?.id).toBe(keptId)
    // The accept told the model it could point back at its own answer
    // instead of being asked to retype it.
    expect(JSON.stringify(state.adapter.requests[2]?.messages)).toContain('reply with exactly')

    // Reopening the run must show the kept answer, not a reply that only
    // pointed back at it: the marker never reaches the model-facing surface.
    const surfaced = state.history.messages().flatMap(message => message.content)
      .flatMap(block => block.type === 'text' ? [block.text] : [])
    expect(surfaced).toContain('A complete answer, already checked in spirit.')
    expect(surfaced.some(text => text.includes(UNCHANGED_ANSWER_MARKER))).toBe(false)
  })

  it('does not overwrite the draft with a premature unchanged marker', async () => {
    const state = setup([
      textRound('The original substantive answer.'),
      textRound(UNCHANGED_ANSWER_MARKER),
      toolRound('submit', 'submit_result', { summary: 'Checked.', evidence: ['reviewed'] }),
      textRound(UNCHANGED_ANSWER_MARKER),
    ])
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools,
      config: { provider: 'test', model: 'm' }, maxTurns: 5 })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: true, text: 'The original substantive answer.',
    } })
  })

  it('still writes a fresh answer when an accepted self-check finds something to add', async () => {
    const state = setup([
      textRound('First pass answer.'),
      toolRound('submit', 'submit_result', {
        summary: 'Found a gap to close.', evidence: ['spotted a missing case'],
      }),
      textRound('Corrected answer covering the missing case.'),
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 4,
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' ? end.outcome.text : undefined)
      .toBe('Corrected answer covering the missing case.')
    expect(state.history.messages().flatMap(message => message.content)
      .some(block => block.type === 'text' && block.text === 'Corrected answer covering the missing case.'))
      .toBe(true)
  })

  it('removes the reserved marker while retaining additional answer text', async () => {
    const state = setup([
      textRound('Draft.'),
      toolRound('submit', 'submit_result', { summary: 'Checked.', evidence: ['reviewed'] }),
      // A model could legitimately write something that happens to share the
      // marker's opening characters; only an exact, sole reply counts.
      textRound(`${UNCHANGED_ANSWER_MARKER} — and one more finding.`),
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 4,
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' ? end.outcome.text : undefined)
      .toBe('— and one more finding.')
  })

  it('deep human-in-loop parks by call id, supports suggestions and free-form, then resumes', async () => {
    const state = setup([
      toolRound('question-1', 'request_user_input', {
        questions: [{
          id: 'database', header: 'Database', question: 'Which database should the implementation target?',
          options: [
            { label: 'PostgreSQL (Recommended)', description: 'Use the production-oriented relational path.' },
            { label: 'SQLite', description: 'Use the smallest local setup.' },
          ],
        }],
      }),
      toolRound('complete-2', 'submit_result', {
        summary: 'Used the human decision', evidence: ['The user selected a database target'],
      }),
      textRound('Implemented for PostgreSQL 17.'),
    ])
    const broker = createUserInputBroker()
    broker.onRequest(request => {
      expect(broker.pending()).toHaveLength(1)
      expect(request.questions[0]?.allowFreeForm).toBe(true)
      broker.resolve(request.requestId, { answers: { database: { answers: ['PostgreSQL 17'] } } })
    })

    const events = await collect({
      mode: 'deep-human-in-loop', userInput: broker,
      registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 5,
    })

    const requestIndex = events.findIndex(event => event.type === 'user-input-request')
    const responseIndex = events.findIndex(event => event.type === 'user-input-response')
    const resultIndex = events.findIndex(event => event.type === 'tool-result'
      && event.call.toolName === 'request_user_input')
    expect(requestIndex).toBeGreaterThan(-1)
    expect(responseIndex).toBeGreaterThan(requestIndex)
    expect(resultIndex).toBeGreaterThan(responseIndex)
    const response = events[responseIndex]
    expect(response?.type === 'user-input-response' ? response.response : undefined).toEqual({
      answers: { database: { answers: ['PostgreSQL 17'] } },
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' ? end.outcome : undefined).toMatchObject({
      mode: 'deep-human-in-loop', completed: true, text: 'Implemented for PostgreSQL 17.',
    })
    expect(broker.pending()).toEqual([])
  })

  it('reports deep prose exhaustion as incomplete when submit_result was never called', async () => {
    const state = setup([textRound('draft one'), textRound('draft two')])
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, maxTurns: 2,
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' ? end.outcome.completed : undefined).toBe(false)
    // The answer on the last step opens the finalize window once; nothing is submitted.
    expect(state.adapter.requests).toHaveLength(3)
    expect(end).toMatchObject({ outcome: { text: 'draft two' } })
  })

  it('does not accept submit_result batched with work whose result was not reviewed', async () => {
    const state = setup([
      toolBatch([
        { id: 'work-1', name: 'echo', args: { value: 'new evidence' } },
        { id: 'early-complete', name: 'submit_result', args: { summary: 'Too early', evidence: ['guess'] } },
      ]),
      textRound('Premature final.'),
      toolRound('valid-complete', 'submit_result', { summary: 'Reviewed', evidence: ['new evidence'] }),
      textRound('Reviewed final.'),
    ])
    const events = await collect({
      mode: 'deep', registry: state.registry, config: { provider: 'test', model: 'm' },
      history: state.history, tools: state.tools, maxTurns: 5,
    })
    const end = events.at(-1)
    expect(end?.type === 'agent-end' ? end.outcome : undefined).toMatchObject({
      completed: true, text: 'Reviewed final.', completion: { summary: 'Reviewed' },
    })
    expect(state.adapter.requests).toHaveLength(4)
  })
})

describe('deep mode at its budget edge', () => {
  const config = { provider: 'test', model: 'm' }

  it('confirms an answer the step budget forced, in the finalize window', async () => {
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      textRound('Answer from evidence.'),
      toolRound('s', 'submit_result', { summary: 'Checked against the echo result.', evidence: ['echo n=1'] }),
      textRound(UNCHANGED_ANSWER_MARKER),
    ])
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: true, text: 'Answer from evidence.',
      reason: { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: true },
    } })
    // The finalize request still offers tools; only exempt ones may run.
    expect(state.adapter.requests[2]?.toolChoice).not.toBe('none')
  })

  it('declines work in the finalize window and still ends as the budget stopped it', async () => {
    let executions = 0
    const state = setup([
      toolRound('e1', 'count', {}),
      textRound('Partial answer.'),
      toolRound('e2', 'count', {}),
      textRound('Partial answer.'),
    ])
    state.tools.register(defineTool({ name: 'count', description: 'Count.', parameters: { type: 'object' }, execute: () => ({ n: ++executions }) }))
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(executions).toBe(1)
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: false, reason: { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: true },
    } })
  })

  it('declines even budget-exempt tools in the finalize window', async () => {
    let asked = 0
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      textRound('Forced answer.'),
      toolRound('a', 'always', {}),
      textRound('Forced answer.'),
    ])
    state.tools.register(defineTool({ name: 'always', description: 'Exempt.', parameters: { type: 'object' }, budgetExempt: true,
      execute: () => ({ n: ++asked }) }))
    await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(asked).toBe(0)
  })

  it('keeps the forced answer and budget reason when the confirmation request fails', async () => {
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      textRound('Forced answer.'),
      [{ type: 'finish', reason: { kind: 'error', failure: { code: 'SERVER', message: 'down' } } }],
    ])
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: false, text: 'Forced answer.', reason: { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: true },
    } })
  })

  it('does not tell turn-end hooks a budget-stopped turn can continue', async () => {
    const seen: boolean[] = []
    const state = setup([toolRound('e1', 'echo', { n: 1 }), textRound('Forced answer.'),
      toolRound('s', 'submit_result', { summary: 'Checked.', evidence: ['echo'] }), textRound(UNCHANGED_ANSWER_MARKER)])
    await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1,
      hooks: { onTurnEnd: context => { seen.push(context.canContinue) } } })
    expect(seen).toEqual([false])
  })

  it('opens no finalize window in basic mode', async () => {
    const state = setup([toolRound('e1', 'echo', { n: 1 }), textRound('Forced answer.'), textRound('unused')])
    await collect({ mode: 'basic', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(state.adapter.requests).toHaveLength(2)
  })

  it('keeps an accepted submission when a later call is only declined by the budget', async () => {
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      toolRound('s', 'submit_result', { summary: 'Checked.', evidence: ['echo n=1'] }),
      toolRound('e2', 'echo', { n: 2 }),
      textRound('Final answer.'),
    ])
    const events = await collect({ mode: 'deep', registry: state.registry, history: state.history, tools: state.tools, config,
      maxTurns: 6, bounds: { maxToolCalls: 1 } })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      completed: true, text: 'Final answer.', reason: { kind: 'budget-exhausted', budget: 'tool-calls', forcedFinalAnswer: true },
    } })
  })

  it('does not hide a stream failure behind a stripped forced call', async () => {
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      [
        { type: 'text-delta', index: 0, text: 'Report so far.' },
        { type: 'block-end', index: 0, block: { type: 'text', text: 'Report so far.' } },
        { type: 'block-end', index: 1, block: { type: 'tool-call', id: ToolCallId('late'), name: 'echo', arguments: '{}' } },
        { type: 'finish', reason: { kind: 'error', failure: { code: 'STREAM_CLOSED', message: 'broken' } } },
      ],
    ])
    const events = await collect({ mode: 'basic', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { reason: { kind: 'error' } } })
  })

  it('treats unlabelled text before a forced call as its preamble, not the answer', async () => {
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      [
        { type: 'text-delta', index: 0, text: 'Let me search the policy next.' },
        { type: 'block-end', index: 0, block: { type: 'text', text: 'Let me search the policy next.' } },
        { type: 'block-end', index: 1, block: { type: 'tool-call', id: ToolCallId('late'), name: 'echo', arguments: '{}' } },
        { type: 'finish', reason: { kind: 'tool-calls' } },
      ],
    ])
    const events = await collect({ mode: 'basic', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    // Asked once more with tools off; still no answer is the budget's stop, not a run error.
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: { text: '', completed: false,
      reason: { kind: 'budget-exhausted', budget: 'steps' } } })
    expect(state.adapter.requests).toHaveLength(3)
  })

  it('keeps the text of a forced answer that also reached for a tool', async () => {
    const state = setup([
      toolRound('e1', 'echo', { n: 1 }),
      [
        { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId('late'), name: 'echo', arguments: '{}' } },
        { type: 'text-delta', index: 1, text: 'Report so far.' },
        { type: 'block-end', index: 1, block: { type: 'text', text: 'Report so far.' } },
        { type: 'finish', reason: { kind: 'tool-calls' } },
      ],
    ])
    const events = await collect({ mode: 'basic', registry: state.registry, history: state.history, tools: state.tools, config, maxTurns: 1 })
    expect(events.at(-1)).toMatchObject({ type: 'agent-end', outcome: {
      text: 'Report so far.', reason: { kind: 'budget-exhausted', budget: 'steps', forcedFinalAnswer: true },
    } })
  })
})
