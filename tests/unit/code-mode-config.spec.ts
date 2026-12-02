import { describe, expect, it } from 'vitest'
import { createAgentRuntime, defineAgent, defineSkill, ModelAdapter, ToolCallId, type ExperimentalCodeModeConfig,
  type GenerateOptions, type RuntimeAgentSessionOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { codeMode } from '../../packages/code-mode/src/index.ts'
import { names, read, workerRequest, write } from '../helpers/managed-team.ts'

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
