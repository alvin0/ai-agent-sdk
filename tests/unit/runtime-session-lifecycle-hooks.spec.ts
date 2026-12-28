import { describe, expect, it, vi } from 'vitest'
import {
  AgentSdkError, createAgentRuntime, ModelAdapter, ToolCallId,
  type GenerateOptions, type RuntimeAgentRunEvent, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { createApprovalBroker, defineHooks, defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { defineToolSource } from '@alvin0/ai-agent-sdk-core/tools'
import { codeMode } from '../../packages/code-mode/src/index.ts'

const definition = { id: 'hook-fixture', instructions: 'Follow the request.', compaction: false as const }

function toolCall(name: string, args = {}): StreamChunk[] {
  return [
    { type: 'block-end', index: 0, block: {
      type: 'tool-call', id: ToolCallId(name), name, arguments: JSON.stringify(args),
    } },
    { type: 'finish', reason: { kind: 'tool-calls' } },
  ]
}

async function setup(...rounds: StreamChunk[][]) {
  const requests: GenerateOptions[] = []
  class Script extends ModelAdapter {
    override async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      requests.push(options)
      yield* rounds[requests.length - 1] ?? [
        { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } },
        { type: 'finish', reason: { kind: 'stop' } },
      ]
    }
  }
  const runtime = await createAgentRuntime({
    providers: [defineModelProviderPlugin({
      id: 'fixture', routes: ['fixture'], displayName: 'Fixture', defaultModel: { provider: 'fixture', id: 'base' },
      setup(registrar) { registrar.registerAdapter(new Script()) },
    })],
  })
  return { runtime, requests }
}

describe('runtime session lifecycle hooks', () => {
  it('closes a started session once, preserving its snapshot and rejecting further work', async () => {
    const { runtime } = await setup()
    const end = vi.fn()
    try {
      const session = runtime.agent(definition).createSession({ lifecycleHooks: { SessionEnd: [{ handler: end }] } })
      await session.run('first')
      await session.run('second')
      const snapshot = session.snapshot()
      const closing = session.close()
      expect(session.close()).toBe(closing)
      await closing
      expect(session.close()).toBe(closing)
      expect(session.snapshot()).toEqual(snapshot)
      expect(end).toHaveBeenCalledOnce()
      expect(end).toHaveBeenCalledWith(expect.objectContaining({ reason: 'close' }))
      const closed = expect.objectContaining({ constructor: AgentSdkError, code: 'SESSION_CLOSED' })
      await expect(session.run('closed')).rejects.toThrow(closed)
      await expect(session.runPending()).rejects.toThrow(closed)
      expect(() => session.stream('closed')).toThrow(closed)
      expect(() => session.inject('closed')).toThrow(closed)
      expect(() => session.reset()).toThrow(closed)
      expect(() => session.compact()).toThrow(closed)
      await runtime.close()
      await session.close()
    } finally { await runtime.close() }
    expect(end).toHaveBeenCalledOnce()
  })

  it('skips SessionEnd when closing a never-run session and after runtime shutdown', async () => {
    const { runtime } = await setup()
    const end = vi.fn()
    try {
      const agent = runtime.agent({ ...definition, lifecycleHooks: { SessionEnd: [{ handler: end }] } })
      await agent.createSession().close()
      expect(end).not.toHaveBeenCalled()
      const session = agent.createSession()
      await session.run('first')
      await runtime.close()
      expect(end).toHaveBeenCalledOnce()
      await session.close()
      expect(end).toHaveBeenCalledOnce()
    } finally { await runtime.close() }
  })

  it('closes started lifecycle hooks without FinalizationRegistry', async () => {
    vi.stubGlobal('FinalizationRegistry', undefined)
    const end = vi.fn()
    try {
      const { runtime } = await setup()
      try {
        const agent = runtime.agent({ ...definition, lifecycleHooks: { SessionEnd: [{ handler: end }] } })
        const explicit = agent.createSession()
        const tracked = agent.createSession()
        await explicit.run('close explicitly')
        await tracked.run('close from the runtime')
        await explicit.close()
        expect(end).toHaveBeenCalledOnce()
        await runtime.close()
        expect(end).toHaveBeenCalledTimes(2)
        await tracked.close()
      } finally { await runtime.close() }
      expect(end).toHaveBeenCalledTimes(2)
    } finally { vi.unstubAllGlobals() }
  })

  it('rejects close during a run and ends the lifecycle once after the run settles and close is retried', async () => {
    const { runtime } = await setup()
    let release!: () => void
    let enter!: () => void
    const gate = new Promise<void>(resolve => { release = resolve })
    const started = new Promise<void>(resolve => { enter = resolve })
    const end = vi.fn()
    try {
      const session = runtime.agent(definition).createSession({ lifecycleHooks: {
        UserPromptSubmit: [{ handler: async () => { enter(); await gate } }],
        SessionEnd: [{ handler: end }],
      } })
      const run = session.run('in flight')
      await started
      await expect(session.close()).rejects.toThrow('Cannot close while a runtime session is active')
      expect(session.isRunning).toBe(true)
      expect(end).not.toHaveBeenCalled()
      release()
      await session.whenIdle()
      await expect(run).resolves.toMatchObject({ text: 'done' })
      expect(end).not.toHaveBeenCalled()
      await session.close()
      expect(end).toHaveBeenCalledOnce()
      expect(end).toHaveBeenCalledWith(expect.objectContaining({ reason: 'close' }))
    } finally { release(); await runtime.close() }
    expect(end).toHaveBeenCalledOnce()
  })

  it('starts once, ends on reset or shutdown, and starts with resume after restoring a snapshot', async () => {
    const { runtime } = await setup()
    const events: string[] = []
    const lifecycleHooks = defineHooks({
      SessionStart: [{ handler: ({ source }) => { events.push(source) } }],
      SessionEnd: [{ handler: async ({ reason }) => { await Promise.resolve(); events.push(reason) } }],
    })
    try {
      const agent = runtime.agent(definition)
      agent.createSession({ lifecycleHooks }).reset()
      const session = agent.createSession({ lifecycleHooks })
      await session.run('first')
      await session.run('second')
      expect(events).toEqual(['startup'])
      const snapshot = session.snapshot()
      session.reset()
      await session.run('after reset')
      expect(events).toEqual(['startup', 'reset', 'startup'])
      await agent.resumeSession(snapshot, { lifecycleHooks }).run('after resume')
      expect(events).toEqual(['startup', 'reset', 'startup', 'resume'])
    } finally { await runtime.close() }
    await runtime.close()
    expect(events).toEqual(['startup', 'reset', 'startup', 'resume', 'close', 'close'])
  })

  it('projects hook messages to callbacks and streams in registration order', async () => {
    const { runtime, requests } = await setup()
    const events: RuntimeAgentRunEvent[] = []
    const streamed: RuntimeAgentRunEvent[] = []
    try {
      const agent = runtime.agent({ ...definition, lifecycleHooks: {
        UserPromptSubmit: [{
          handler: () => ({ systemMessage: 'definition only', additionalContext: 'definition context' }),
        }],
      } })
      const session = agent.createSession({ lifecycleHooks: [{
        UserPromptSubmit: [{
          handler: () => ({ systemMessage: 'session only', additionalContext: 'session context' }),
        }],
      }] })
      await session.run('first', { onEvent: event => { events.push(event) } })
      const handle = session.stream('second')
      for await (const event of handle) streamed.push(event)
      await handle.result
      for (const observed of [events, streamed]) {
        const messages = observed.filter(event => event.type === 'hook-system-message')
        expect(messages.map(event => event.message)).toEqual(['definition only', 'session only'])
        expect(messages[0]).toMatchObject({
          schemaVersion: 1, runId: expect.any(String), traceId: expect.any(String), hookEventName: 'UserPromptSubmit',
        })
      }
      const wire = JSON.stringify(requests)
      expect(wire).toContain('definition context')
      expect(wire).toContain('session context')
      expect(wire.indexOf('definition context')).toBeLessThan(wire.indexOf('session context'))
      for (const text of ['definition only', 'session only']) expect(wire).not.toContain(text)
    } finally { await runtime.close() }
  })

  it('delivers a one-shot SessionEnd message before its stream completes', async () => {
    const { runtime } = await setup()
    const end = vi.fn(() => ({ systemMessage: 'one-shot closed' }))
    try {
      const agent = runtime.agent({ ...definition, lifecycleHooks: { SessionEnd: [{ handler: end }] } })
      const handle = agent.stream('single run')
      const messages: string[] = []
      for await (const event of handle) {
        if (event.type === 'hook-system-message') messages.push(event.message)
      }
      await handle.result
      expect(messages).toEqual(['one-shot closed'])
      expect(end).toHaveBeenCalledWith(expect.objectContaining({ reason: 'close', runId: handle.runId }))
    } finally { await runtime.close() }
    expect(end).toHaveBeenCalledOnce()
  })

  it('wraps a background hook message in the next run envelope', async () => {
    const { runtime } = await setup()
    let release!: () => void
    const gate = new Promise<void>(resolve => { release = resolve })
    try {
      const session = runtime.agent(definition).createSession({ lifecycleHooks: {
        Stop: [{ async: true, handler: async () => {
          await gate
          return { systemMessage: 'background notice' }
        } }],
      } })
      const first = await session.run('first')
      release()
      const handle = session.stream('second')
      const messages: RuntimeAgentRunEvent[] = []
      for await (const event of handle) {
        if (event.type === 'hook-system-message') messages.push(event)
      }
      await handle.result
      expect(first.runId).not.toBe(handle.runId)
      expect(messages).toEqual([expect.objectContaining({ message: 'background notice', runId: handle.runId })])
    } finally { release(); await runtime.close() }
  })

  it('denies a session tool and rewrites the result of a tool from a session source after approval', async () => {
    const { runtime, requests } = await setup(toolCall('protected_tool'), toolCall('source_tool'))
    const denied = vi.fn(() => 'unexpected')
    const execute = vi.fn(() => 'original result')
    const inspect = vi.fn()
    const permission = vi.fn()
    const approvals = createApprovalBroker()
    try {
      const session = runtime.agent(definition).createSession({
        tools: [defineTool({ name: 'protected_tool', description: 'Protected fixture', parameters: { type: 'object' },
          execute: denied })],
        toolSources: [defineToolSource({ id: 'fixture-source', snapshot: () => ({ revision: '1', tools: [
          defineTool({ name: 'source_tool', description: 'Read a fixture', parameters: { type: 'object' }, execute }),
        ] }) })],
        approvals,
        interceptors: [{ name: 'inspect', async before(call, next) { inspect(call.toolName); return next() } }],
        lifecycleHooks: {
          PreToolUse: [
            { matcher: 'protected_tool', handler: () => ({ decision: 'deny', reason: 'protected fixture' }) },
            { matcher: 'source_tool', handler: () => ({ decision: 'ask', reason: 'review fixture' }) },
          ],
          PermissionRequest: [{ handler: permission }],
          PostToolUse: [{ matcher: 'source_tool', handler: () => ({
            updatedResult: [{ type: 'text', text: 'replacement result' }],
          }) }],
        },
      })
      const result = await session.run('Call the two tools.', { onEvent: event => {
        if (event.type === 'approval-request') approvals.resolve(event.request.approvalRequestId, 'allow')
      } })
      expect(result.completed).toBe(true)
      expect(denied).not.toHaveBeenCalled()
      expect(execute).toHaveBeenCalledOnce()
      expect(inspect).toHaveBeenCalledWith('source_tool')
      expect(permission).toHaveBeenCalledWith(expect.objectContaining({ toolName: 'source_tool' }))
      expect(JSON.stringify(requests[1]!.messages)).toContain('protected fixture')
      expect(JSON.stringify(requests[2]!.messages)).toContain('replacement result')
      expect(JSON.stringify(requests[2]!.messages)).not.toContain('original result')
    } finally { await runtime.close() }
  })

  it('includes the parent call ID in hooks for a code-mode child', async () => {
    const { runtime } = await setup(toolCall('run_code', { code: 'return 1' }))
    const before = vi.fn()
    const after = vi.fn()
    const provider = codeMode({ executor: { id: 'hook-executor', async execute(_request, bridge) {
      const child = await bridge.call('child', {})
      return { result: child.ok, logs: [] }
    } } })
    try {
      const session = runtime.agent({ ...definition, experimentalCodeMode: { provider } }).createSession({
        tools: [defineTool({ name: 'child', description: 'Read a fixture', parameters: { type: 'object' },
          execute: () => 'value' })],
        lifecycleHooks: {
          PreToolUse: [{ matcher: 'child', handler: before }],
          PostToolUse: [{ matcher: 'child', handler: after }],
        },
      })
      await session.run('Use the child tool from code mode.')
      for (const hook of [before, after]) expect(hook).toHaveBeenCalledWith(
        expect.objectContaining({ toolName: 'child', parentCallId: 'run_code' }),
      )
    } finally { await runtime.close() }
  })

  it.each([{ decision: 'block', reason: 'blocked' }, { continue: false, stopReason: 'blocked' }] as const)(
    'reports a prompt stop and ends the failed lifecycle once with %j', async output => {
      const { runtime, requests } = await setup()
      const end = vi.fn()
      try {
        const session = runtime.agent(definition).createSession({ lifecycleHooks: {
          UserPromptSubmit: [{ handler: () => output }],
          SessionEnd: [{ handler: end }],
        } })
        await expect(session.run('blocked')).rejects.toMatchObject({
          code: 'LIFECYCLE_HOOK_STOP', message: 'blocked', report: {
            status: 'error', errors: expect.arrayContaining([expect.objectContaining({ code: 'LIFECYCLE_HOOK_STOP' })]),
          },
        })
        expect(requests).toHaveLength(0)
        expect(end).toHaveBeenCalledWith(expect.objectContaining({ reason: 'error' }))
      } finally { await runtime.close() }
      expect(end).toHaveBeenCalledOnce()
    },
  )

  it('reports a stop from the turn loop through the stream and result', async () => {
    const { runtime } = await setup()
    const events: RuntimeAgentRunEvent[] = []
    try {
      const session = runtime.agent(definition).createSession({ lifecycleHooks: {
        Stop: [{ handler: () => ({ continue: false, stopReason: 'halt after the model answered' }) }],
        SessionEnd: [{ handler: () => ({ systemMessage: 'ended with an error' }) }],
      } })
      const handle = session.stream('answer')
      for await (const event of handle) events.push(event)
      await expect(handle.result).rejects.toMatchObject({
        code: 'LIFECYCLE_HOOK_STOP', message: 'halt after the model answered',
      })
      expect(events).toContainEqual(expect.objectContaining({
        type: 'hook-system-message', hookEventName: 'SessionEnd', message: 'ended with an error',
      }))
      const report = await handle.report
      expect(report.errors.map(error => error.code)).toEqual([
        'USAGE_MISSING', 'LIFECYCLE_HOOK_STOP', 'LIFECYCLE_HOOK_STOP', 'LIFECYCLE_HOOK_STOP',
      ])
      expect(events.at(-1)).toMatchObject({ type: 'error', error: { code: 'LIFECYCLE_HOOK_STOP' } })
    } finally { await runtime.close() }
  })

  it('fires model switch hooks for a first-run override and when the next run returns to the bound model', async () => {
    const { runtime, requests } = await setup()
    const switches: string[] = []
    try {
      const session = runtime.agent(definition).createSession({ lifecycleHooks: {
        PreModelSwitch: [{ handler: ({ fromModel, toModel }) => { switches.push(`pre:${fromModel}->${toModel}`) } }],
        PostModelSwitch: [{
          handler: ({ fromModel, toModel }) => { switches.push(`post:${fromModel}->${toModel}`) },
        }],
      } })
      await session.run('override', { model: { provider: 'fixture', id: 'override' } })
      await session.run('bound')
      expect(requests.map(request => request.model)).toEqual(['override', 'base'])
      expect(switches).toEqual([
        'pre:base->override', 'post:base->override', 'pre:override->base', 'post:override->base',
      ])
    } finally { await runtime.close() }
  })

  it('ends a runtime team member on team close with subagent hooks in the same run', async () => {
    const { runtime } = await setup()
    const events: string[] = []
    try {
      const agent = runtime.agent(definition)
      const team = runtime.team({ id: 'hook-team', members: [
        { name: 'lead', agent },
        { name: 'worker', agent, session: { lifecycleHooks: {
          SessionStart: [{ handler: ({ hookEventName }) => { events.push(hookEventName) } }],
          SubagentStart: [{ handler: ({ hookEventName }) => { events.push(hookEventName) } }],
          SubagentStop: [{ handler: ({ hookEventName }) => { events.push(hookEventName) } }],
          SessionEnd: [{ handler: ({ hookEventName }) => { events.push(hookEventName) } }],
        } } },
      ] })
      await team.run('worker', 'Complete a task.')
      await expect(team.session('worker').close()).rejects.toMatchObject({
        code: 'TEAM_AGENT_OWNERSHIP_INVALID', message: expect.stringContaining('The team owns'),
      })
      expect(events).toEqual(['SessionStart', 'SubagentStart', 'SubagentStop'])
      await expect(team.run('worker', 'Continue the task.')).resolves.toMatchObject({ text: 'done' })
      await team.close()
      expect(events).toEqual(['SessionStart', 'SubagentStart', 'SubagentStop', 'SubagentStart', 'SubagentStop',
        'SessionEnd'])
    } finally { await runtime.close() }
    expect(events.filter(event => event === 'SessionEnd')).toHaveLength(1)
  })
})
