import { expect, it, vi } from 'vitest'
import { createAgentRuntime, ModelAdapter, ToolCallId, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineTool, experimentalNestedToolPort } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'

class Model extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  calls: string[] = []
  override async resolveModel(provider: string, id: string) { return { provider, id, name: id } }
  override async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
    this.requests.push(request)
    const name = this.calls.shift()
    if (name) {
      yield { type: 'block-end', index: 0, block: { type: 'tool-call', name, arguments: '{}',
        id: ToolCallId('call-' + this.requests.length) } }
      yield { type: 'finish', reason: { kind: 'tool-calls' } }
    } else {
      yield { type: 'block-end', index: 0, block: { type: 'text', text: '{}' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
}

async function setup(throwOn?: number, initialTools = 0) {
  const model = new Model()
  const runtime = await createAgentRuntime({ providers: [defineModelProviderPlugin({
    id: 'fixture', routes: ['fixture'], displayName: 'Exposure fixture',
    setup(registrar) { registrar.registerAdapter(model) },
  })] })
  const execute = vi.fn(() => 7)
  const read = defineTool({ name: 'read', description: 'Source child', parameters: {}, execute })
  let generation = 0
  let resolves = 0
  const program = defineTool({
    name: 'run', description: 'Program', parameters: {},
    experimentalProgramContext(catalog) {
      if (++resolves === throwOn) throw new Error('catalog unavailable')
      return 'catalog-' + resolves + '[' + catalog.map(d => d.description).join(',') + ']'
    },
    async execute(_, context) {
      const result = await experimentalNestedToolPort(context)!.call('read', {})
      return result.ok ? result.value : result.code
    },
  })
  const agent = runtime.agent({ id: 'test', instructions: 'Test', model: { provider: 'fixture', id: 'fixture' },
    ...throwOn === undefined ? {} : { outputFormat: { type: 'json_schema' as const, name: 'answer', schema: {} } },
    compaction: false, tools: [program], toolSources: [{
      kind: 'tool-source', apiVersion: 1, id: 'source',
      snapshot: () => ({ revision: String(generation), tools: generation === 1 ? [read] :
          Array.from({ length: initialTools }, (_, i) => ({ ...read, name: 'item_' + i })) }),
    }] })
  return { runtime, agent, execute, model, advance: () => ++generation }
}

it.each(['code-only', 'both'] as const)('enforces %s at request and dispatch', async exposure => {
  const { runtime, agent, execute, model, advance } = await setup()
  const approve = vi.fn(async () => 'allow' as const)
  const parents: (string | undefined)[] = []
  try {
    const session = agent.createSession({
      experimentalPrograms: [{ tool: 'run', allow: ['read', 'absent'], maxCalls: 1, exposure }],
      approvals: { request: approve }, interceptors: [{ name: 'policy', async before(call) {
        if (call.toolName !== 'read') return { kind: 'allow' }
        parents.push(call.parentCallId)
        return { kind: 'ask' }
      } }],
    })
    advance()
    model.calls = ['read', 'run']
    const outputs: unknown[] = []
    await session.run('start', { onEvent(e) { if (e.type === 'tool-result') outputs.push(e.output) } })
    const hidden = exposure === 'code-only'
    const count = hidden ? 1 : 2
    expect(outputs[0]).toMatchObject(hidden ? { error: { code: 'UNKNOWN_TOOL' } } : { value: 7 })
    expect(outputs[1]).toMatchObject({ value: 7 })
    expect(approve).toHaveBeenCalledTimes(count)
    expect(execute).toHaveBeenCalledTimes(count)
    expect(parents).toEqual(hidden ? ['call-2'] : [undefined, 'call-2'])
    for (const [i, req] of model.requests.entries()) {
      expect(req.tools?.map(t => t.name).sort()).toEqual(hidden ? ['run'] : ['read', 'run'])
      expect(JSON.stringify(req.messages)).toContain('catalog-' + (i + 1) + '[Source child]')
    }
    advance()
    await session.run('next generation')
    const messages = JSON.stringify(model.requests.at(-1)?.messages)
    expect(messages).toContain('catalog-4[]')
    expect(messages).not.toContain('Source child')
  } finally { await runtime.close() }
})

it('rejects an unknown exposure and recursive grants at session creation', async () => {
  const { runtime, agent } = await setup()
  try {
    const grant = { tool: 'run', allow: ['read'], maxCalls: 1 }
    expect(() => agent.createSession({ experimentalPrograms: [{ ...grant, exposure: 'other' as 'both' }] }))
      .toThrow(/exposure/)
    expect(() => agent.createSession({ experimentalPrograms: [{ ...grant, allow: ['run'], exposure: 'code-only' }] }))
      .toThrow(/may not call program/)
  } finally { await runtime.close() }
})

it('keeps the previous section on callback failure and refreshes for the structured final round', async () => {
  const { runtime, agent, model, advance } = await setup(2)
  try {
    const session = agent.createSession({
      experimentalPrograms: [{ tool: 'run', allow: ['read'], maxCalls: 1, exposure: 'code-only' }],
    })
    advance()
    model.calls = ['run']
    await session.run('finish')
    const sections = model.requests.map(req => JSON.stringify(req.messages))
    expect(sections).toHaveLength(3)
    expect(sections[0]).toContain('catalog-1[Source child]')
    expect(sections[1]).toContain('catalog-1[Source child]')
    expect(sections[2]).toContain('catalog-3[Source child]')
    expect(sections[2]).not.toContain('catalog-1[Source child]')
  } finally { await runtime.close() }
})

it('refreshes a source selector and runs its newly discovered child through approval', async () => {
  const { runtime, agent, execute, model, advance } = await setup(undefined, 2)
  try {
    const parents: (string | undefined)[] = []
    const approve = vi.fn(async () => 'allow' as const)
    const session = agent.createSession({
      experimentalPrograms: [{ tool: 'run', allow: ['absent', { source: 'source' }], maxCalls: 1, exposure: 'code-only' }],
      approvals: { request: approve }, interceptors: [{ name: 'policy', async before(call) {
        if (call.toolName !== 'read') return { kind: 'allow' }
        parents.push(call.parentCallId)
        return { kind: 'ask' }
      } }],
    })
    await session.run('first generation')
    expect(JSON.stringify(model.requests[0]?.messages)).toContain('[Source child,Source child]')
    advance()
    model.calls = ['read', 'run']
    const outputs: unknown[] = []
    await session.run('second generation', { onEvent(e) { if (e.type === 'tool-result') outputs.push(e.output) } })
    expect(outputs[0]).toMatchObject({ error: { code: 'UNKNOWN_TOOL' } })
    expect(outputs[1]).toMatchObject({ value: 7 })
    expect(parents).toEqual(['call-3'])
    expect(approve).toHaveBeenCalledTimes(1)
    expect(execute).toHaveBeenCalledTimes(1)
    for (const request of model.requests) expect(request.tools?.map(t => t.name)).toEqual(['run'])
    expect(JSON.stringify(model.requests[1]?.messages)).toContain('catalog-2[Source child]')
  } finally { await runtime.close() }
})

it.each([256, 257])('handles a source containing %i tools at program start', async count => {
  const { runtime, agent, model } = await setup(undefined, count)
  try {
    const session = agent.createSession({ experimentalPrograms: [{ tool: 'run', maxCalls: 1,
      allow: [{ source: 'source' }, 'item_0', 'absent'], exposure: 'code-only' }] })
    model.calls = ['run']
    const outputs: unknown[] = []
    await session.run('start', { onEvent(e) { if (e.type === 'tool-result') outputs.push(e.output) } })
    const messages = JSON.stringify(model.requests[0]?.messages)
    expect(model.requests[0]?.tools?.map(t => t.name)).toEqual(['run'])
    if (count === 257) {
      expect(messages).toContain('PROGRAM_GRANT_TOO_LARGE')
      expect(messages).not.toContain('Source child')
      expect(outputs[0]).toMatchObject({ error: { code: 'PROGRAM_GRANT_TOO_LARGE' } })
    } else {
      expect(messages).toContain('Source child')
      expect(outputs[0]).toMatchObject({ value: 'PROGRAM_TOOL_NOT_ALLOWED' })
    }
  } finally { await runtime.close() }
})
