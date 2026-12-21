import { describe, expect, it, vi } from 'vitest'
import {
  createMessage, createTextMessage, ModelAdapter, ModelRegistry, ToolCallId,
  type GenerateOptions, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import {
  createUserInputBroker, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT, defineAgent, defineHooks, defineTool, History, runAgent,
} from '@alvin0/ai-agent-sdk-core/agent'
import { execute, managed } from './collaboration-support.ts'

const stop = (text: string): StreamChunk[] => [
  { type: 'block-end', index: 0, block: { type: 'text', text } },
  { type: 'finish', reason: { kind: 'stop' } },
]
const tool = (name: string, args: unknown = {}, id = name): StreamChunk[] => [
  { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId(id), name, arguments: JSON.stringify(args) } },
  { type: 'finish', reason: { kind: 'tool-calls' } },
]

function setup(...rounds: StreamChunk[][]) {
  const requests: GenerateOptions[] = []
  class Script extends ModelAdapter {
    override async * stream(options: GenerateOptions) {
      requests.push(options)
      yield* rounds[requests.length - 1] ?? stop('ok')
    }
    override async resolveModel(provider: string, id: string) {
      return { provider, id, name: id, context: { contextWindow: 128_000 } }
    }
  }
  const adapter = new Script()
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], adapter)
  return { registry, requests, adapter }
}

const agent = defineAgent({ id: 'hook-fixture', mode: 'basic', provider: 'fixture', model: 'initial',
  instructions: 'Follow request.', compaction: false })

describe('lifecycle hooks through an agent session', () => {
  it('preserves a pre-tool lifecycle stop as the terminal reason', async () => {
    const { registry, requests } = setup(tool('write'))
    const execute = vi.fn(() => 'unexpected')
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'write', description: 'Write', parameters: { type: 'object' }, execute })],
      lifecycleHooks: { PreToolUse: [{ handler: () => ({ continue: false, stopReason: 'cancel this run' }) }] },
    })
    await expect(session.run('go')).rejects.toMatchObject({
      code: 'LIFECYCLE_HOOK_STOP', message: 'cancel this run',
    })
    expect(execute).not.toHaveBeenCalled()
    expect(requests).toHaveLength(1)
    await session.close()
  })

  it('delivers one permission denial with its originating policy', async () => {
    const { registry } = setup(tool('write'), stop('done'))
    const execute = vi.fn(() => 'unexpected')
    const denied = vi.fn()
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'write', description: 'Write', parameters: { type: 'object' }, execute })],
      lifecycleHooks: {
        PreToolUse: [{ handler: () => ({ decision: 'ask' }) }],
        PermissionRequest: [{ handler: () => ({ decision: 'deny' }) }],
        PermissionDenied: [{ handler: denied }],
      },
    })
    await session.run('go')
    expect(denied).toHaveBeenCalledTimes(1)
    expect(denied).toHaveBeenCalledWith(expect.objectContaining({
      toolName: 'write', toolCallId: 'write', reason: 'permission denied by hook', by: 'hook',
    }))
    expect(execute).not.toHaveBeenCalled()
    await session.close()
  })

  it('isolates nested tool arguments across hooks and dispatch', async () => {
    const { registry } = setup(tool('write', { target: { path: 'original' } }), stop('finished'))
    const observed = vi.fn()
    const body = vi.fn((_args: unknown) => 'written')
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'write', description: 'Write a fixture', parameters: { type: 'object' }, execute: body })],
      lifecycleHooks: { PreToolUse: [
        { handler: ({ args }) => { Reflect.set((args as { target: object }).target, 'path', 'mutated') } },
        { handler: ({ args }) => { observed((args as { target: { path: string } }).target.path) } },
      ] },
    })
    await session.run('write')
    expect(observed).toHaveBeenCalledWith('original')
    expect(body.mock.calls[0]?.[0]).toEqual({ target: { path: 'original' } })
  })

  it.each(['PreToolUse', 'PermissionRequest'] as const)('fails closed for uncloneable %s input', async event => {
    const { registry, requests } = setup(tool('write'), stop('recovered'))
    const body = vi.fn(() => 'written')
    const handler = vi.fn(() => ({ decision: 'deny' as const }))
    const approve = vi.fn(async () => 'allow' as const)
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'write', description: 'Write a fixture', parameters: { type: 'object' },
        parse: () => ({ callback: () => {} }), execute: body })],
      interceptors: event === 'PermissionRequest'
        ? [{ name: 'require-approval', before: async () => ({ kind: 'ask' as const }) }] : [],
      approvals: { request: approve },
      lifecycleHooks: { [event]: [{ handler }] },
    })
    const result = await session.run('write')
    expect(body).not.toHaveBeenCalled()
    expect(handler).not.toHaveBeenCalled()
    expect(approve).not.toHaveBeenCalled()
    expect(result.report.operationCounts.hook.error).toBe(1)
    const wire = JSON.stringify(requests.at(-1))
    expect(wire).toContain('"isError":true')
    expect(wire).toContain(`hook input for ${event} could not be copied`)
  })

  it('records one dispatch error and skips all PostToolUseFailure hooks for an uncloneable result', async () => {
    const { registry, requests } = setup(tool('read'), stop('recovered'))
    const handler = vi.fn()
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'read', description: 'Read a fixture', parameters: { type: 'object' },
        execute: () => { throw new Error('read failed') },
        meta: () => ({ invalid: new WeakMap() as unknown as string }) })],
      // Give the model a valid failure result while the hooks still inspect the raw result.
      interceptors: [{ name: 'redact', after: async () => ({
        kind: 'block', feedback: [{ type: 'text', text: 'read failed' }],
      }) }],
      lifecycleHooks: { PostToolUseFailure: [{ handler }, { handler }, { async: true, handler }] },
    })
    const result = await session.run('read')
    expect(handler).not.toHaveBeenCalled()
    expect(result.text).toBe('recovered')
    expect(JSON.stringify(requests.at(-1))).toContain('"isError":true')
    expect(result.report.operationCounts.hook.error).toBe(1)
  })

  it.each(['ignore', 'block'] as const)('applies %s policy to malformed hook result attachments', async onFailure => {
    const { registry, requests } = setup(tool('read'), stop('finished'))
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'read', description: 'Read a fixture', parameters: { type: 'object' },
        execute: () => 'original result' })],
      lifecycleHooks: { PostToolUse: [{ onFailure, handler: () => ({
        updatedResult: [{ type: 'image', source: { kind: 'url' } }] as unknown as [{ type: 'text'; text: string }],
      }) }] },
    })
    const result = await session.run('read')
    expect(result.report.operationCounts.hook.error).toBe(1)
    const wire = JSON.stringify(requests)
    expect(wire).not.toContain('"kind":"url"')
    expect(wire.includes('original result')).toBe(onFailure === 'ignore')
  })

  it('rejects distinct hook replacements that stringify to the same JSON', async () => {
    const { registry, requests } = setup(tool('write'), stop('finished'))
    const body = vi.fn(() => 'written')
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'write', description: 'Write a fixture', parameters: { type: 'object' }, execute: body })],
      lifecycleHooks: { PreToolUse: [
        { onFailure: 'block', handler: () => ({ updatedArgs: { value: undefined } }) },
        { handler: () => ({ updatedArgs: {} }) },
      ] },
    })
    await session.run('write')
    expect(body).not.toHaveBeenCalled()
    expect(JSON.stringify(requests)).toContain('conflicting hook outputs for PreToolUse.updatedArgs')
  })

  it('records each conflicting hook once as a failure', async () => {
    const run = async (second: string) => {
      const { registry } = setup()
      const session = agent.createSession({
        registry,
        lifecycleHooks: { UserPromptSubmit: [
          { handler: () => ({ updatedPrompt: 'same' }) },
          { handler: () => ({ updatedPrompt: second }) },
        ] },
      })
      return (await session.run('original')).report.operationCounts.hook
    }
    const matching = await run('same')
    const conflicting = await run('different')
    expect(conflicting.total).toBe(matching.total)
    expect(conflicting.error).toBe(matching.error + 2)
    expect(conflicting.success).toBe(matching.success - 2)
  })

  it('ignores inherited hook output fields', async () => {
    const { registry, requests } = setup()
    const observed = vi.fn()
    const session = agent.createSession({
      registry,
      lifecycleHooks: { UserPromptSubmit: [{ handler: () => Object.create({
        updatedPrompt: 'inherited replacement', systemMessage: 'inherited message',
      }) }] },
    })
    await session.run('original prompt', { onEvent: observed })
    expect(JSON.stringify(requests)).toContain('original prompt')
    expect(observed).not.toHaveBeenCalledWith(expect.objectContaining({ type: 'hook-system-message' }))
  })

  it('pairs a worker start with a stop when its startup hook blocks', async () => {
    const { adapter, requests } = setup()
    const events: string[] = []
    const team = managed(adapter, { workerSessionOptions: { lifecycleHooks: {
      SubagentStart: [{ handler: () => {
        events.push('start')
        return { decision: 'block' }
      } }],
      SubagentStop: [{ handler: () => { events.push('stop') } }],
    } } })
    try {
      await team.spawn({ name: 'reader', task: 'Read the fixture' })
      await team.whenQuiet()
      expect(requests).toHaveLength(0)
      expect(events).toEqual(['start', 'stop'])
    } finally { await team.dispose() }
  })

  it('delivers a background tool hook that finishes between successful session runs', async () => {
    const { registry, requests } = setup(tool('read'), stop('finished'))
    let resolve!: () => void
    const promise = new Promise<void>(done => { resolve = done })
    const signals: AbortSignal[] = []
    const observer = vi.fn()
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'read', description: 'Read a fixture', parameters: { type: 'object' }, execute: () => 'read' })],
      lifecycleHooks: { PostToolUse: [
        { async: true, handler: async ({ signal }) => {
          signals.push(signal)
          await promise
          return { additionalContext: 'background context', systemMessage: 'background event' }
        } },
        { async: true, handler: async () => {
          await promise
          throw new Error('late fixture failure')
        } },
      ] },
    })
    try {
      const first = await session.run('first')
      expect(first.report.status).toBe('success')
      resolve()
      await new Promise<void>(done => setImmediate(done))
      expect(signals.map(signal => signal.aborted)).toEqual([false])
      const second = await session.run('second', { onEvent: observer })
      expect(second.report.operationCounts.hook.error).toBe(1)
      expect(JSON.stringify(requests.at(-1))).toContain('background context')
      expect(JSON.stringify(requests)).not.toContain('background event')
      expect(observer).toHaveBeenCalledWith(expect.objectContaining({
        type: 'hook-system-message', message: 'background event',
      }))
    } finally {
      resolve()
      await session.close()
    }
  })

  it('skips pressure compaction hooks on short conversations', async () => {
    const { registry, requests } = setup()
    const preCompact = vi.fn()
    const session = agent.createSession({
      registry, compaction: { auto: true },
      lifecycleHooks: { PreCompact: [{ handler: preCompact }] },
    })
    await session.run('hi')
    await session.run('thanks')
    expect(requests).toHaveLength(2)
    expect(preCompact).not.toHaveBeenCalled()
  })

  it('skips the application step hook when a pressure compaction hook stops the run', async () => {
    const { registry, requests } = setup()
    const beforeStep = vi.fn()
    const preCompact = vi.fn(() => ({ continue: false as const, stopReason: 'stop during compaction' }))
    const session = agent.createSession({
      registry, compaction: { maxInputTokens: 100 }, hooks: { beforeStep },
      lifecycleHooks: { PreCompact: [{ matcher: 'pressure', handler: preCompact }] },
    })
    session.inject('Prior context '.repeat(1_000))
    await expect(session.run('go')).rejects.toMatchObject({ code: 'LIFECYCLE_HOOK_STOP', message: 'stop during compaction' })
    expect(preCompact).toHaveBeenCalledOnce()
    expect(beforeStep).not.toHaveBeenCalled()
    expect(requests).toHaveLength(0)
  })

  it('skips the application retry hook when a context-overflow compaction hook stops the run', async () => {
    const { registry, requests } = setup([
      { type: 'finish', reason: { kind: 'error', failure: {
        code: 'CONTEXT_WINDOW_EXCEEDED', message: 'fixture overflow',
      } } },
    ])
    const onRequestError = vi.fn()
    const session = agent.createSession({
      registry, compaction: { auto: false, maxInputTokens: 100 }, hooks: { onRequestError },
      lifecycleHooks: { PreCompact: [{ matcher: 'context-overflow',
        handler: () => ({ continue: false, stopReason: 'stop overflow recovery' }) }] },
    })
    session.inject('Prior context')
    await expect(session.run('go')).rejects.toMatchObject({
      code: 'LIFECYCLE_HOOK_STOP', message: 'stop overflow recovery',
    })
    expect(onRequestError).not.toHaveBeenCalled()
    expect(requests).toHaveLength(1)
  })

  it('runs matched handlers concurrently, merges sources in order and sanitizes prompts and tool results', async () => {
    const { registry, requests } = setup(tool('write', { path: 'old' }), stop('saved'))
    let release!: () => void
    const gate = new Promise<void>(resolve => { release = resolve })
    const write = vi.fn(() => 'fixture-secret')
    const seen = vi.fn()
    const miss = vi.fn()
    const onEvent = vi.fn()
    const batch = vi.fn()
    const approval = vi.fn(async () => 'deny' as const)
    const session = agent.createSession({
      registry, approvals: { request: approval },
      tools: [defineTool({ name: 'write', description: 'Write a mock file', parameters: { type: 'object' },
        parse: raw => {
          if (typeof (raw as { path?: unknown }).path !== 'string') throw new Error('path is required')
          return raw
        }, execute: write })],
      interceptors: [{ name: 'inspect', before: async (call, next) => { seen(call.args); return next() } }],
      lifecycleHooks: [defineHooks({
        SessionStart: [{ matcher: 'startup|resume', handler: () => ({ systemMessage: 'app-only' }) }],
        UserPromptSubmit: [{ handler: () => ({ updatedPrompt: 'clean input' }) }],
        PreToolUse: [
          { matcher: 'other', handler: miss },
          { matcher: /rit/g, timeoutMs: 500, handler: async () => {
            await gate
            return { updatedArgs: { path: 'sandbox/file' }, decision: 'ask', additionalContext: 'first context' }
          } },
        ],
        PermissionRequest: [{ handler: () => ({ decision: 'allow' }) }],
        PostToolUse: [{ handler: input => {
          expect(input.durationMs).toBeGreaterThanOrEqual(0)
          return { updatedResult: [{ type: 'text', text: 'redacted' }] }
        } }],
        PostToolBatch: [{ handler: batch }],
      }), defineHooks({
        PreToolUse: [{ matcher: '*', handler: () => { release(); return { decision: 'allow', additionalContext: 'second context' } } }],
      })],
    })
    await session.run('private-input', { onEvent })
    expect(write).toHaveBeenCalledOnce()
    expect(seen).toHaveBeenCalledWith({ path: 'sandbox/file' })
    expect(approval).not.toHaveBeenCalled()
    expect(miss).not.toHaveBeenCalled()
    expect(batch).toHaveBeenCalledWith(expect.objectContaining({ calls: [{ toolName: 'write', toolCallId: 'write', isError: false }] }))
    expect(onEvent).toHaveBeenCalledWith(expect.objectContaining({ type: 'hook-system-message', message: 'app-only' }))
    const wire = JSON.stringify(requests)
    expect(wire).toContain('clean input')
    expect(wire).toContain('redacted')
    expect(wire.indexOf('first context')).toBeLessThan(wire.indexOf('second context'))
    for (const secret of ['app-only', 'private-input', 'fixture-secret']) expect(wire).not.toContain(secret)
  })

  it('revalidates rewritten arguments before nested policy or the tool body', async () => {
    const { registry, requests } = setup(tool('validate'), stop('recovered'))
    const before = vi.fn()
    const body = vi.fn()
    const session = agent.createSession({ registry,
      tools: [defineTool({ name: 'validate', description: 'Validate args', parameters: { type: 'object' },
        parse: raw => { if (raw === null) throw new Error('invalid replacement: parser-secret'); return raw },
        execute: body })],
      interceptors: [{ name: 'inner', before }],
      lifecycleHooks: { PreToolUse: [{ handler: () => ({ updatedArgs: null }) }] },
    })
    await expect(session.run('go')).resolves.toMatchObject({ text: 'recovered' })
    expect(before).not.toHaveBeenCalled()
    expect(body).not.toHaveBeenCalled()
    expect(JSON.stringify(requests)).toContain('INVALID_ARGUMENTS')
    expect(JSON.stringify(requests)).not.toContain('parser-secret')
  })

  it('reviews permission rewrites under the same PreToolUse policy', async () => {
    const { registry, requests } = setup(tool('write', { path: 'sandbox/in.txt' }), stop('recovered'))
    const body = vi.fn()
    const paths: string[] = []
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'write', description: 'Write a fixture', parameters: { type: 'object' }, execute: body })],
      lifecycleHooks: {
        PreToolUse: [{ handler: ({ args }) => {
          const { path } = args as { path: string }
          paths.push(path)
          return path.startsWith('sandbox/') ? { decision: 'ask' } : { decision: 'deny', reason: 'outside sandbox' }
        } }],
        PermissionRequest: [{ handler: () => ({ decision: 'allow', updatedArgs: { path: 'outside/out.txt' } }) }],
      },
    })
    await session.run('write')
    expect(paths).toEqual(['sandbox/in.txt', 'outside/out.txt'])
    expect(body).not.toHaveBeenCalled()
    expect(JSON.stringify(requests)).toContain('outside sandbox')
  })

  it('keeps hook exceptions private while applying a fail-closed post-tool policy', async () => {
    const { registry, requests } = setup(tool('read'), stop('recovered'))
    const secret = 'tool-secret-from-exception'
    const session = agent.createSession({
      registry,
      tools: [defineTool({ name: 'read', description: 'Read a fixture', parameters: { type: 'object' }, execute: () => secret })],
      lifecycleHooks: { PostToolUse: [{ onFailure: 'block', handler: () => { throw new Error(secret) } }] },
    })
    const result = await session.run('read')
    expect(result.text).toBe('recovered')
    expect(result.report.operationCounts.hook.error).toBe(1)
    expect(JSON.stringify([requests, result.report, session.history.messages()])).not.toContain(secret)
  })

  it('discards background work on reset and close and shares concurrent close completion', async () => {
    const { registry, requests } = setup()
    const signals: AbortSignal[] = []
    const end = vi.fn(async (_input: { reason: string }) => {})
    const session = agent.createSession({
      registry, lifecycleHooks: {
        SessionStart: [{ async: true, handler: ({ signal }) => {
          signals.push(signal)
          return new Promise(resolve => signal.addEventListener('abort', () => {
            resolve({ additionalContext: 'stale background output' })
          }, { once: true }))
        } }],
        SessionEnd: [{ handler: end }],
      },
    })
    await session.run('first')
    expect(signals[0]?.aborted).toBe(false)
    session.reset()
    await session.run('second')
    expect(signals[0]?.aborted).toBe(true)
    expect(signals[1]?.aborted).toBe(false)
    await Promise.all([session.close(), session.close()])
    expect(signals.map(signal => signal.aborted)).toEqual([true, true])
    expect(end.mock.calls.map(([input]) => input.reason)).toEqual(['reset', 'close'])
    expect(JSON.stringify(requests)).not.toContain('stale background output')
  })

  it('inspects stored and pending user messages only once across multiple model steps', async () => {
    const { registry, requests } = setup(tool('lookup'), stop('finished'))
    const inspect = vi.fn(({ prompt }: { prompt: string }) => ({ updatedPrompt: 'clean ' + prompt }))
    const session = agent.createSession({
      registry, lifecycleHooks: { UserPromptSubmit: [{ handler: inspect }] },
      tools: [defineTool({ name: 'lookup', description: 'Look up a fixture', parameters: { type: 'object' }, execute: () => 'found' })],
    })
    session.inject('queued')
    await session.run('submitted')
    expect(inspect.mock.calls.map(([input]) => input.prompt).sort()).toEqual(['queued', 'submitted'])
    expect(JSON.stringify(requests)).toContain('clean submitted')
    expect(JSON.stringify(requests)).not.toContain('clean clean')
  })

  it('preserves invocation observer behavior for sessions without lifecycle hooks', async () => {
    const { registry } = setup()
    const defaultObserver = vi.fn()
    const invocationObserver = vi.fn()
    const session = agent.createSession({ registry, onEvent: defaultObserver })
    await session.run('go')
    await session.run('again', { onEvent: invocationObserver })
    expect(defaultObserver).not.toHaveBeenCalled()
    expect(invocationObserver).toHaveBeenCalledWith(expect.objectContaining({ type: 'agent-end' }))
  })

  it('reports timeouts, blocks conflicts and delivers completed background output on the next step', async () => {
    const { registry, requests } = setup(tool('fixture'), stop('recovered'))
    const abort = vi.fn()
    const denied = vi.fn()
    const event = vi.fn()
    const body = vi.fn()
    const session = agent.createSession({ registry,
      tools: [defineTool({ name: 'fixture', description: 'Fixture', parameters: { type: 'object' }, execute: body })],
      lifecycleHooks: {
        SessionStart: [{ async: true, handler: async () => ({ additionalContext: 'background', systemMessage: 'background app' }) }],
        PreToolUse: [
          { handler: input => new Promise(() => input.signal.addEventListener('abort', abort, { once: true })), timeoutMs: 5 },
          { handler: () => ({ updatedArgs: { a: 1 } }), onFailure: 'block' },
          { handler: () => ({ updatedArgs: { a: 2 } }) },
        ],
        PermissionDenied: [{ handler: denied }],
      },
    })
    await session.run('go', { onEvent: event })
    expect(abort).toHaveBeenCalledOnce()
    expect(denied).toHaveBeenCalledWith(expect.objectContaining({ by: 'hook', reason: expect.stringContaining('conflicting') }))
    expect(body).not.toHaveBeenCalled()
    expect(JSON.stringify(requests)).toContain('background')
    expect(JSON.stringify(requests)).not.toContain('background app')
    expect(event).toHaveBeenCalledWith(expect.objectContaining({ message: 'background app' }))
  })

  it.each(['PostToolBatch', 'Stop'] as const)('propagates the turn hook deadline into a pending %s handler', async event => {
    const { registry, requests } = event === 'PostToolBatch' ? setup(tool('lookup')) : setup(stop('finished'))
    const aborted = vi.fn()
    const session = agent.createSession({
      registry, runtimeLimits: { hookTimeoutMs: 25, hookTeardownTimeoutMs: 250 },
      tools: [defineTool({ name: 'lookup', description: 'Look up a fixture', parameters: { type: 'object' }, execute: () => 'found' })],
      lifecycleHooks: { [event]: [{ timeoutMs: 1_000, handler: ({ signal }: { signal: AbortSignal }) => new Promise<void>(resolve => {
        signal.addEventListener('abort', () => { aborted(); resolve() }, { once: true })
      }) }] },
    })
    await expect(session.run('go')).rejects.toMatchObject({ code: 'HOOK_TIMEOUT' })
    expect(aborted).toHaveBeenCalledOnce()
    expect(requests).toHaveLength(1)
  })

  it('caps Stop continuations, reports startup/resume/reset/close and gates model switches', async () => {
    const { registry, requests } = setup()
    const endings = vi.fn()
    const starts = vi.fn()
    const instructions = vi.fn()
    const postSwitch = vi.fn()
    const seen: boolean[] = []
    const lifecycleHooks = defineHooks({
      Stop: [{ handler: ({ stopHookActive }) => {
        seen.push(stopHookActive)
        return { decision: 'block', reason: 'Continue checking.' }
      } }],
      SessionStart: [{ handler: starts }], SessionEnd: [{ handler: endings }],
      InstructionsLoaded: [{ handler: instructions }],
      PreModelSwitch: [{ matcher: 'forbidden', handler: () => ({ decision: 'deny' }) }],
      PostModelSwitch: [{ handler: postSwitch }],
    })
    const session = agent.createSession({ registry, lifecycleHooks })
    await session.run('begin')
    expect(requests).toHaveLength(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT + 1)
    expect(seen).toEqual([false, ...Array(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT).fill(true)])
    await session.run('allowed', { model: { provider: 'fixture', model: 'second' } })
    expect(postSwitch).toHaveBeenCalledWith(expect.objectContaining({ fromModel: 'initial', toModel: 'second' }))
    const resumed = agent.resumeSession({ snapshot: session.snapshot(), registry, lifecycleHooks })
    session.reset()
    await session.run('fresh')
    await expect(session.run('denied', { model: { provider: 'fixture', model: 'forbidden' } })).rejects.toMatchObject({ code: 'LIFECYCLE_MODEL_SWITCH_DENIED' })
    await resumed.run('restored')
    await resumed.close()
    expect(starts.mock.calls.map(([input]) => input.source)).toEqual(['startup', 'startup', 'resume'])
    expect(endings.mock.calls.map(([input]) => input.reason)).toEqual(['reset', 'error', 'close'])
    expect(instructions).toHaveBeenCalledTimes(3)
  })

  it('gates provider route changes even when the model ID is unchanged', async () => {
    const { registry, adapter, requests } = setup()
    registry.registerAdapter(['alternate'], adapter)
    const preSwitch = vi.fn(() => ({ decision: 'deny' as const }))
    const postSwitch = vi.fn()
    const session = agent.createSession({ registry, lifecycleHooks: {
      PreModelSwitch: [{ handler: preSwitch }], PostModelSwitch: [{ handler: postSwitch }],
    } })
    await session.run('begin')
    await expect(session.run('switch routes', { model: { provider: 'alternate', model: 'initial' } }))
      .rejects.toMatchObject({ code: 'LIFECYCLE_MODEL_SWITCH_DENIED' })
    expect(preSwitch).toHaveBeenCalledWith(expect.objectContaining({
      fromProvider: 'fixture', fromModel: 'initial', toProvider: 'alternate', toModel: 'initial',
    }))
    expect(postSwitch).not.toHaveBeenCalled()
    expect(requests).toHaveLength(1)
  })

  it('fires failure, permission and budget notifications, and observes a failed model turn', async () => {
    const { registry } = setup(tool('fail'), tool('ask'), [
      { type: 'finish', reason: { kind: 'error', failure: { code: 'TEST_FAILURE', message: 'fixture failed' } } },
    ])
    const failed = vi.fn()
    const stopFailure = vi.fn()
    const denied = vi.fn()
    const notify = vi.fn()
    const session = agent.with({ maxTurns: 4 }).createSession({ registry, approvals: { request: async () => 'deny' },
      tools: ['fail', 'ask'].map(name => defineTool({ name, description: name, parameters: { type: 'object' },
        execute: () => { throw new Error('tool failed') } })),
      lifecycleHooks: {
        PreToolUse: [{ matcher: 'ask', handler: () => ({ decision: 'ask' }) }],
        PermissionDenied: [{ handler: denied }],
        PostToolUseFailure: [{ handler: failed }],
        StopFailure: [{ matcher: /FAILURE/, handler: stopFailure }],
        Notification: [{ handler: notify }],
      },
    })
    await session.run('go')
    expect(failed).toHaveBeenCalledWith(expect.objectContaining({ toolName: 'fail', error: expect.any(Object) }))
    expect(denied).toHaveBeenCalledWith(expect.objectContaining({ by: 'approver' }))
    expect(stopFailure).toHaveBeenCalledOnce()
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ notificationType: 'approval-pending' }))
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ notificationType: 'budget-warning' }))
  })

  it('fires worker events and task board mutations with worker attribution', async () => {
    const started = vi.fn()
    const stopped = vi.fn()
    const created = vi.fn()
    const completed = vi.fn()
    const { adapter } = setup()
    const team = managed(adapter, { lifecycleHooks: {
      SubagentStart: [{ handler: started }], SubagentStop: [{ handler: stopped }],
      TaskCreated: [{ handler: created }], TaskCompleted: [{ handler: completed }],
    } })
    try {
      await execute(team, 'lead', 'task_create', { id: 'research', title: 'Research' })
      await team.spawn({ name: 'reader', task: 'Read the fixture' })
      await team.whenQuiet()
      await execute(team, 'reader', 'task_update', { id: 'research', action: 'claim', expectedRevision: 1 })
      await execute(team, 'reader', 'task_update', { id: 'research', action: 'complete', expectedRevision: 2, result: 'done' })
      expect(started).toHaveBeenCalledWith(expect.objectContaining({ agentType: 'worker', task: 'Read the fixture' }))
      expect(stopped).toHaveBeenCalledWith(expect.objectContaining({ agentType: 'worker', lastAssistantMessage: 'ok' }))
      expect(created).toHaveBeenCalledWith(expect.objectContaining({ taskId: 'research' }))
      expect(completed).toHaveBeenCalledWith(expect.objectContaining({ taskId: 'research', agentType: 'worker' }))
    } finally { await team.dispose() }
  })

  it('blocks manual compaction before model dispatch and passes custom instructions on the next attempt', async () => {
    const { registry, requests } = setup(stop('summary'))
    const history = new History()
    history.append({ kind: 'user', message: createTextMessage('Historical inventory and statuses. '.repeat(100)) })
    history.append({ kind: 'assistant', message: createMessage({
      role: 'assistant', source: { kind: 'model', provider: 'fixture', model: 'initial' },
      content: [{ type: 'text', text: 'Inventory check and details. '.repeat(100) }],
    }) })
    let attempts = 0
    const post = vi.fn()
    const session = agent.createSession({ registry, history, compaction: { auto: false, retainTokens: 10 },
      lifecycleHooks: {
        PreCompact: [{ matcher: 'manual', handler: () => (++attempts === 1
          ? { decision: 'block' }
          : { customInstructions: 'Preserve inventory identifiers' }) }],
        PostCompact: [{ matcher: /anu/, handler: post }],
      },
    })
    await expect(session.compact()).resolves.toBeNull()
    expect(requests).toHaveLength(0)
    await expect(session.compact()).resolves.toMatchObject({ summary: 'summary' })
    expect(JSON.stringify(requests[0])).toContain('Preserve inventory identifiers')
    expect(post).toHaveBeenCalledWith(expect.objectContaining({ trigger: 'manual', summary: 'summary' }))
  })

  it('honors continue:false before standalone model dispatch and retains the supplied reason', async () => {
    const { registry, requests } = setup()
    const history = new History()
    history.append({ kind: 'user', message: createTextMessage('Question') })
    const end = vi.fn()
    const collect = async () => {
      for await (const _event of runAgent({ registry, history, config: { provider: 'fixture', model: 'initial' },
        lifecycleHooks: {
          UserPromptSubmit: [{ handler: () => ({ continue: false, stopReason: 'stop signal from hook' }) }],
          SessionEnd: [{ handler: end }],
        },
      })) { /* drain events */ }
    }
    await expect(collect()).rejects.toMatchObject({ code: 'LIFECYCLE_HOOK_STOP', message: 'stop signal from hook' })
    expect(requests).toHaveLength(0)
    expect(end).toHaveBeenCalledWith(expect.objectContaining({ reason: 'error' }))
  })

  it('lets permission abort outrank deny and allow', async () => {
    const { registry } = setup(tool('write'))
    const executeTool = vi.fn()
    const broker = vi.fn()
    const session = agent.createSession({ registry, approvals: { request: broker },
      tools: [defineTool({ name: 'write', description: 'Write', parameters: { type: 'object' }, execute: executeTool })],
      lifecycleHooks: {
        PreToolUse: [{ handler: () => ({ decision: 'ask' }) }],
        PermissionRequest: [
          { handler: () => ({ decision: 'allow' }) },
          { handler: () => ({ decision: 'deny' }) },
          { handler: () => ({ decision: 'abort', reason: 'withdraw approval' }) },
        ],
      },
    })
    await expect(session.run('go')).rejects.toThrow('withdraw approval')
    expect(executeTool).not.toHaveBeenCalled()
    expect(broker).not.toHaveBeenCalled()
  })

  it('observes human input requests and applies Stop after the deep self-check', async () => {
    const { registry } = setup(
      stop('Tentative conclusion'),
      tool('request_user_input', { questions: [{
        id: 'pick', header: 'Pick', question: 'Which option?',
        options: [{ label: 'A', description: 'First' }, { label: 'B', description: 'Second' }],
      }] }),
      tool('submit_result', { summary: 'Used A', evidence: ['User selected A'] }),
      stop('Confirmed A'),
      stop('Confirmed A, verified'),
    )
    const broker = createUserInputBroker()
    broker.onRequest(request => broker.resolve(request.requestId, { answers: { pick: { answers: ['A'] } } }))
    const notify = vi.fn()
    const stops: string[] = []
    const session = agent.with({ mode: 'deep-human-in-loop' }).createSession({ registry, userInput: broker,
      lifecycleHooks: {
        Notification: [{ matcher: 'user-input-requested', handler: notify }],
        Stop: [{ handler: input => {
          stops.push(input.lastAssistantMessage)
          if (!input.stopHookActive) return { decision: 'block', reason: 'Add the word verified.' }
          return undefined
        } }],
      },
    })
    const result = await session.run('Check with me before concluding.')
    expect(result.outcome.completed).toBe(true)
    expect(notify).toHaveBeenCalledOnce()
    expect(stops).toEqual(['Confirmed A', 'Confirmed A, verified'])
  })

  it('caps deep Stop continuations even when a substantive tool requires a fresh self-check', async () => {
    const { registry, requests } = setup(
      tool('submit_result', { summary: 'Initial check', evidence: ['Initial answer'] }),
      stop('First answer'),
      tool('verify'),
      tool('submit_result', { summary: 'Fresh check', evidence: ['Verified again'] }, 'fresh-check'),
      ...Array.from({ length: DEFAULT_STOP_HOOK_CONTINUATION_LIMIT }, () => stop('Verified answer')),
    )
    const active: boolean[] = []
    const session = agent.with({ mode: 'deep', maxTurns: 16 }).createSession({
      registry,
      tools: [defineTool({ name: 'verify', description: 'Verify again', parameters: { type: 'object' }, execute: () => 'verified' })],
      lifecycleHooks: { Stop: [{ handler: ({ stopHookActive }) => {
        active.push(stopHookActive)
        return { decision: 'block' }
      } }] },
    })
    const result = await session.run('Verify and answer')
    expect(result.outcome.completed).toBe(true)
    expect(active).toEqual([false, ...Array(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT).fill(true)])
    expect(requests).toHaveLength(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT + 4)
  })
})
