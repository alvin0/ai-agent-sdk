import type { ToolDefinition } from '@alvin0/ai-agent-sdk-core/agent'
import { defineToolSource } from '@alvin0/ai-agent-sdk-core/tools'
import { describe, expect, it } from 'vitest'
import { createAgentRuntime, defineAgent, defineSkill, ModelAdapter, ToolCallId, type ExperimentalCodeModeConfig,
  type GenerateOptions, type RuntimeAgentSessionOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { codeMode } from '../../packages/code-mode/src/index.ts'
import { names, read, setup as managedSetup, workerRequest, write } from '../helpers/managed-team.ts'

const provider = codeMode({ executor: { id: 'fixture', async execute() { return { logs: [], result: 1 } } } })
const definition = { id: 'fixture', instructions: 'Test', model: { provider: 'fixture', id: 'scripted' },
  tools: [read, write], compaction: false as const }

async function setup(infrastructure = true, invoke?: string) {
  const requests: GenerateOptions[] = []
  class Model extends ModelAdapter {
    override async resolveModel(provider: string, id: string) { return { provider, id, name: id } }
    override async *stream(request: GenerateOptions): AsyncIterable<StreamChunk> {
      requests.push(request)
      if (requests.length === 1 && invoke) {
        yield { type: 'block-end', index: 0, block: { type: 'tool-call', name: invoke, id: ToolCallId('js-1'),
          arguments: '{"code":"return 1"}' } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
        return
      }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const runtime = await createAgentRuntime({
    ...infrastructure ? { experimentalCodeMode: provider } : {},
    providers: [defineModelProviderPlugin({ id: 'fixture', routes: ['fixture'], displayName: 'Fixture',
      setup(registrar) { registrar.registerAdapter(new Model()) } })],
  })
  return { runtime, requests }
}

type AgentConfig = true | ExperimentalCodeModeConfig
type SessionConfig = RuntimeAgentSessionOptions['experimentalCodeMode']
const cases: [string, AgentConfig | undefined, SessionConfig, string[]][] = [
  ['runtime only', undefined, undefined, ['read_file', 'write_file']],
  ['agent true', true, undefined, ['run_code']],
  ['agent object', { toolName: 'js', allow: ['write_file'] }, undefined, ['read_file', 'js']],
  ['session disables', true, false, ['read_file', 'write_file']],
  ['session keeps agent tools hidden', true, { allow: ['read_file'] }, ['run_code']],
  ['session narrows', { exposure: 'both' }, { exposure: 'code-only', allow: ['read_file'],
    limits: { wallMs: 100 }, maxCalls: 1 }, ['write_file', 'run_code']],
]

describe('three-tier code mode configuration', () => {
  it.each(cases)('%s', async (_label, config, scope, expected) => {
    const { runtime, requests } = await setup()
    try {
      const agent = runtime.agent(defineAgent({ ...definition, ...config ? { experimentalCodeMode: config } : {} }))
      await agent.createSession(scope === undefined ? {} : { experimentalCodeMode: scope }).run('start')
      expect(names(requests[0]!)).toEqual(expected)
    } finally { await runtime.close() }
  })

  it.each(['code-only', 'both'] as const)('exposes the direct route after an interceptor denial with %s', async exposure => {
    const { runtime, requests } = await setup(true, 'run_code')
    const nestedWrite = codeMode({ executor: { id: 'fixture', async execute(_req, bridge) {
      const attempt = await bridge.call('write_file', {})
      return { logs: [], result: attempt.ok ? 'written' : attempt.code }
    } } })
    try {
      const agent = runtime.agent({ ...definition, experimentalCodeMode: { provider: nestedWrite, exposure } })
      const session = agent.createSession({ interceptors: [{ name: 'deny-nested-write', async before(call, next) {
        if (call.toolName === 'write_file' && call.parentCallId) return { kind: 'deny', reason: 'Direct writes only' }
        return next()
      } }] })
      await session.run('start')
      const next = requests[1]!
      expect(JSON.stringify(next.messages)).toContain('TOOL_DENIED')
      expect(names(next).includes('write_file')).toBe(exposure === 'both')
    } finally { await runtime.close() }
  })

  it.each([{ allow: ['write_file'] }, { maxCalls: 11 }, { limits: { wallMs: 60_001 } },
    { limits: { mysteryLimit: 10 } }, { exposure: 'both' }] as const)('rejects widening %j', async scope => {
    const { runtime } = await setup()
    try {
      const agent = runtime.agent({ ...definition, experimentalCodeMode: { allow: ['read_file'], maxCalls: 10 } })
      expect(() => agent.createSession({ experimentalCodeMode: scope })).toThrow(TypeError)
    } finally { await runtime.close() }
  })

  it('leaves skill tools with the model when the default grant is code-only', async () => {
    const { runtime, requests } = await setup()
    const skill = defineSkill({ id: 'guide', name: 'Guide', description: 'Guide.', instructions: 'Read.' })
    try {
      await runtime.agent({ ...definition, skills: [skill], experimentalCodeMode: true }).createSession().run('start')
      const visible = names(requests[0]!)
      expect(visible).toEqual(['load_skill', 'search_skill_resources', 'read_skill_resource', 'run_code'])
    } finally { await runtime.close() }
  })

  it('rejects session enablement and missing providers, and accepts an agent provider', async () => {
    const { runtime } = await setup(false)
    try {
      expect(() => runtime.agent(definition).createSession({ experimentalCodeMode: {} })).toThrow(TypeError)
      expect(() => runtime.agent({ ...definition, experimentalCodeMode: true }))
        .toThrow(expect.objectContaining({ code: 'CODE_MODE_EXECUTOR_MISSING' }))
      const agent = runtime.agent({ ...definition, experimentalCodeMode: { provider } })
      expect(() => agent.createSession({ experimentalPrograms: [{ tool: 'run_code', allow: [], maxCalls: 1 }] }))
        .toThrow(TypeError)
      expect(() => agent.createSession({ tools: [{ ...read, name: 'run_code' }] })).toThrow(TypeError)
    } finally { await runtime.close() }
  })

  it('binds the selected provider, limits and grant through a resumed session', async () => {
    const { runtime } = await setup(true, 'js')
    const chosen = codeMode({ limits: { cpuMs: 25 }, prelude: 'const helper = 4',
      executor: { id: 'override', async execute(request, bridge) {
        const first = await bridge.call('read_file', {})
        const second = await bridge.call('read_file', {})
        return { logs: [], result: [request.limits.cpuMs, request.limits.wallMs, request.prelude ?? '',
          request.catalog.map(tool => tool.name), first.ok && first.value, !second.ok && second.code] }
      } },
    })
    try {
      const agent = runtime.agent({ ...definition, experimentalCodeMode: {
        provider: chosen, toolName: 'js', limits: { wallMs: 1200 }, allow: ['read_file', 'write_file'],
      } })
      const resumed = agent.resumeSession(agent.createSession().snapshot(), { experimentalCodeMode: {
        allow: ['read_file'], maxCalls: 1, limits: { wallMs: 600 },
      } })
      const outputs: unknown[] = []
      await resumed.run('start', { onEvent(event) { if (event.type === 'tool-result') outputs.push(event.output) } })
      expect(outputs[0]).toMatchObject({ value: {
        result: [25, 600, 'const helper = 4', ['read_file'], 'contents', 'PROGRAM_CALL_CAP'],
        toolsUsed: [{ name: 'read_file', calls: 2, failed: 1 }],
      } })
    } finally { await runtime.close() }
  })

  it.each([false, true])('requires an explicit code tool in restricted roles (listed=%s)', async listed => {
    const workerTemplate = defineAgent({ ...definition, model: 'scripted', provider: 'test',
      experimentalCodeMode: { provider, toolName: 'js' } })
    const tools = listed ? ['js', 'read_file', 'unavailable_tool'] : ['read_file']
    const { request } = await workerRequest({ workerTemplate, roles: [{ name: 'reader', description: 'Read', tools }] },
      { task: 'Read', role: 'reader' })
    expect(names(request).includes('js')).toBe(listed)
    expect(names(request).includes('read_file')).toBe(!listed)
    expect(names(request)).not.toContain('write_file')
  })
})

function source(id: string, ...names: string[]) {
  return defineToolSource({ id, snapshot: () => ({ revision: '1', tools: names.map(name => ({ ...read, name })) }) })
}

it('includes agent and session sources in the default grant', async () => {
  const { runtime, requests } = await setup()
  try {
    const agent = runtime.agent({ ...definition, experimentalCodeMode: true, toolSources: [source('a', 'remote_a')] })
    await agent.createSession({ toolSources: [source('b', 'remote_b')] }).run('start')
    expect(names(requests[0]!)).toEqual(['run_code'])
    const block = JSON.stringify(requests[0]?.messages)
    for (const name of ['read_file', 'write_file', 'remote_a', 'remote_b']) expect(block).toContain(name)
  } finally { await runtime.close() }
})

it.each([
  { allow: [{ source: 'a' }], expected: ['remote_a', 'remote_b'] },
  { allow: ['remote_b', 'remote_c', 'write_file'], expected: ['remote_b'] },
])('intersects the session grant $allow with the agent on all three paths', async ({ allow, expected }) => {
  const { runtime, requests } = await setup(true, 'run_code')
  const executor = codeMode({ executor: { id: 'probe', async execute(request, bridge) {
    const refused = await bridge.call('remote_c', {})
    return { result: [request.catalog.map(tool => tool.name), !refused.ok && refused.code], logs: [] }
  } } })
  try {
    const agent = runtime.agent({ ...definition, toolSources: [source('a', 'remote_a', 'remote_b')],
      experimentalCodeMode: { provider: executor, allow: ['read_file', { source: 'a' }] } })
    expect(() => agent.createSession({ experimentalCodeMode: { allow: [{ source: 'b' }] } })).toThrow(TypeError)
    const session = agent.createSession({ toolSources: [source('b', 'remote_c')], experimentalCodeMode: { allow } })
    const outputs: unknown[] = []
    await session.run('start', { onEvent(e) { if (e.type === 'tool-result') outputs.push(e.output) } })
    expect(outputs[0]).toMatchObject({ value: { result: [expected, 'PROGRAM_TOOL_NOT_ALLOWED'] } })
    for (const name of ['remote_a', 'remote_b', 'remote_c', 'read_file', 'write_file']) {
      expect(names(requests[0]!).includes(name)).toBe(['remote_c', 'write_file'].includes(name))
      expect(JSON.stringify(requests[0]?.messages).includes(name)).toBe(expected.includes(name))
    }
  } finally { await runtime.close() }
})

it('validates selector shape and the 64-entry limit at every configuration tier', async () => {
  const { runtime } = await setup()
  try {
    const agent = runtime.agent({ ...definition, experimentalCodeMode: true })
    for (const allow of [[{ source: '' }], [{ source: 'a', other: true }], [{ typo: 'a' }],
      [{ get source() { throw new Error('getter ran') } }], Array(65).fill({ source: 'a' })]) {
      expect(() => runtime.agent({ ...definition, experimentalCodeMode: { allow: allow as never } })).toThrow(TypeError)
      expect(() => agent.createSession({ experimentalCodeMode: { allow: allow as never } })).toThrow(TypeError)
      expect(() => agent.createSession({ experimentalPrograms: [{ tool: 'p', maxCalls: 1, allow: allow as never }] }))
        .toThrow(TypeError)
    }
  } finally { await runtime.close() }
})

it('keeps team controls visible alongside a default source grant', async () => {
  const { runtime, requests } = await setup()
  try {
    const agent = runtime.agent({ ...definition, experimentalCodeMode: true, toolSources: [source('a', 'remote')] })
    const team = runtime.team({ id: 'ops', members: [{ name: 'lead', agent, tools: true }] })
    await team.run('lead', 'start')
    const visible = names(requests[0]!)
    expect(visible).toEqual(expect.arrayContaining(['list_agents', 'send_message', 'run_code']))
    expect(visible).not.toContain('remote')
  } finally { await runtime.close() }
})

it('preserves source selectors in a restricted worker role', async () => {
  const { runtime } = await setup(true, 'remote')
  const captured: ToolDefinition[] = []
  try {
    const agent = runtime.agent({ ...definition, toolSources: [source('a', 'remote')] })
    await agent.createSession({ interceptors: [{ name: 'collect', async before(call) {
      if (call.tool) captured.push(call.tool)
      return { kind: 'allow' }
    } }] }).run('start')
    expect(captured.map(tool => tool.name)).toEqual(['remote'])
    const workerTemplate = defineAgent({ ...definition, model: 'scripted', provider: 'test',
      experimentalCodeMode: { provider, allow: [{ source: 'a' }] } })
    const { request } = await workerRequest({ workerTemplate, workerSessionOptions: { tools: [...captured, write] },
      roles: [{ name: 'reader', description: 'Read', tools: ['run_code', 'remote', 'write_file'] }] },
    { task: 'Read', role: 'reader' })
    expect(names(request)).toEqual(expect.arrayContaining(['run_code', 'write_file']))
    expect(names(request)).not.toContain('remote')
    expect(JSON.stringify(request.messages)).toContain('remote')
  } finally { await runtime.close() }
})

it.each(['submit_result', 'request_user_input'])('reserves %s for SDK control', async tool => {
  const { runtime } = await setup()
  try {
    expect(() => runtime.agent({ ...definition, experimentalCodeMode: { toolName: tool } }).createSession())
      .toThrow(TypeError)
    expect(() => runtime.agent(definition).createSession({ experimentalPrograms: [{ tool, allow: [], maxCalls: 1 }] }))
      .toThrow(TypeError)
  } finally { await runtime.close() }
})

it.each(['legacy', 'lean'] as const)('keeps %s managed controls outside the default grant', async modelToolSurface => {
  const lead = defineAgent({ ...definition, model: 'scripted', provider: 'test', tools: [], toolChoice: { type: 'tool', name: 'run_code' },
    experimentalCodeMode: { provider } })
  const { managed } = managedSetup({ lead, modelToolSurface })
  try { expect(managed.lead.options.experimentalPrograms?.[0]?.allow).toEqual([]) }
  finally { await managed.dispose() }
})

it('rejects a forced hidden choice during session creation', async () => {
  const { runtime } = await setup()
  try {
    const agent = runtime.agent({ ...definition, toolChoice: { type: 'tool', name: 'write_file' },
      experimentalCodeMode: true })
    expect(() => agent.createSession()).toThrow(/toolChoice.*write_file.*code-only/)
    expect(() => agent.createSession({ experimentalCodeMode: false })).not.toThrow()
  } finally { await runtime.close() }
})

it('rejects native children in both grant APIs', async () => {
  const { runtime, requests } = await setup()
  const nativeTools = [{ type: 'native', name: 'web-search' }] as const
  try {
    expect(() => runtime.agent({ ...definition, nativeTools, experimentalCodeMode: { allow: ['web-search'] } })
      .createSession()).toThrow(/native.*web-search/i)
    expect(() => runtime.agent({ ...definition, nativeTools }).createSession({
      experimentalPrograms: [{ tool: 'program', allow: ['web-search'], maxCalls: 1 }],
    })).toThrow(/native.*web-search/i)
    await runtime.agent({ ...definition, nativeTools, experimentalCodeMode: true }).createSession().run('search')
    expect(names(requests[0]!)).toEqual(['run_code', 'web-search'])
    const declaration = requests[0]!.messages?.find(message =>
      message.source.kind === 'app' && message.source.producer.startsWith('context-section:program:'))
    const block = declaration?.content[0]
    expect(block?.type).toBe('text')
    if (block?.type === 'text') expect(block.text).not.toContain('web-search')
  } finally { await runtime.close() }
})

it('declares explicitly granted mode tools', async () => {
  const { runtime, requests } = await setup()
  try {
    const agent = runtime.agent({ ...definition, mode: 'deep-human-in-loop', maxTurns: 1,
      experimentalCodeMode: { allow: ['request_user_input'] } })
    await agent.createSession({ userInput: { async request() { return 'abort' } } }).run('start')
    expect(JSON.stringify(requests[0]?.messages)).toContain('request_user_input')
    expect(names(requests[0]!)).not.toContain('request_user_input')
  } finally { await runtime.close() }
})

it('retires declarations when resuming with code mode disabled', async () => {
  const { runtime, requests } = await setup()
  try {
    const agent = runtime.agent({ ...definition, experimentalCodeMode: true })
    const first = agent.createSession()
    await first.run('start')
    expect(JSON.stringify(requests[0]?.messages)).toContain('declare const tools')
    const resumed = agent.resumeSession(first.snapshot(), { experimentalCodeMode: false })
    await resumed.run('continue')
    const declarationWrites = () => resumed.snapshot().history.entries.filter(({ event }) =>
      event.kind === 'user' && event.message.source.kind === 'app' && event.message.source.producer.includes('program'))
    expect(declarationWrites()).toHaveLength(2)
    await resumed.run('again')
    expect(declarationWrites()).toHaveLength(2)
    expect(JSON.stringify(requests.at(-1)?.messages)).not.toContain('declare const tools')
  } finally { await runtime.close() }
})

it.each(['basic', 'deep'] as const)('budgets only model-visible schemas in %s mode', async mode => {
  const lead = defineAgent({ ...definition, model: 'scripted', provider: 'test', compaction: {}, mode, maxTurns: 1,
    experimentalCodeMode: { provider } })
  const { managed, adapter } = managedSetup({ lead })
  try {
    await managed.lead.run('start')
    const schemas: GenerateOptions['tools'] = managed.lead['compactor']!['input'].tools()
    expect(schemas?.map(tool => tool.name)).toEqual(names(adapter.requests[0]!))
  } finally { await managed.dispose() }
})

it('keeps an application-owned program-like section across resume', async () => {
  const { runtime, requests } = await setup()
  try {
    const agent = runtime.agent(definition)
    const first = agent.createSession({ contextSections: [{ id: 'program-ab', resolve: () =>
      ({ revision: '1', text: 'application-owned instructions' }) }] })
    await first.run('start')
    await agent.resumeSession(first.snapshot()).run('continue')
    expect(JSON.stringify(requests.at(-1)?.messages)).toContain('application-owned instructions')
  } finally { await runtime.close() }
})

it('refuses a top-level submission in both grant APIs', async () => {
  const { runtime } = await setup()
  try {
    const allow = ['submit_result']
    expect(() => runtime.agent({ ...definition, mode: 'deep', experimentalCodeMode: { allow } }).createSession())
      .toThrow(TypeError)
    expect(() => runtime.agent(definition).createSession({ experimentalPrograms: [{ tool: 'p', maxCalls: 1, allow }] }))
      .toThrow(TypeError)
  } finally { await runtime.close() }
})

it('narrows 65 inherited static tools to one', async () => {
  const { runtime, requests } = await setup()
  try {
    const tools = Array.from({ length: 65 }, (_, i) => ({ ...read, name: 'item_' + i }))
    await runtime.agent({ ...definition, tools, experimentalCodeMode: true })
      .createSession({ experimentalCodeMode: { allow: ['item_64'] } }).run('start')
    expect(names(requests[0]!)).toEqual(['run_code'])
    expect(JSON.stringify(requests[0]?.messages)).toContain('item_64')
  } finally { await runtime.close() }
})

it('skips the inactive native grant when disabled', async () => {
  const { runtime, requests } = await setup()
  try {
    await runtime.agent({ ...definition, nativeTools: [{ type: 'native', name: 'web-search' }],
      experimentalCodeMode: { allow: ['web-search'] } }).createSession({ experimentalCodeMode: false }).run('start')
    expect(names(requests[0]!)).toContain('web-search')
  } finally { await runtime.close() }
})
