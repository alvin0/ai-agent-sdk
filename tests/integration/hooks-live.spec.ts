import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import {
  createAgentRuntime, createMessage, createTextMessage, ReasoningEffortId, type ModelRegistry,
} from '@alvin0/ai-agent-sdk-core'
import {
  createApprovalBroker, createManagedAgentTeam, createUserInputBroker, DEFAULT_STOP_HOOK_CONTINUATION_LIMIT,
  defineAgent, defineHooks, defineSkill, defineTool, History, HOOK_EVENT_NAMES, runAgent,
  type HookEventName, type HookInput, type HooksConfig,
} from '@alvin0/ai-agent-sdk-core/agent'
import { assertLiveModelReachable, liveHooksModel } from '../helpers/live-hooks-model.ts'

const selection = liveHooksModel()
const { provider, model } = selection
const output = resolve('.temp/hooks-live', new Date().toISOString().replace(/[:.]/g, '-'))
const coverage = new Map<HookEventName, Set<string>>()
const switchModel = process.env.HOOKS_LIVE_SWITCH_MODEL?.trim()
let switchSkipReason: string | undefined
const agent = defineAgent({ id: 'live-hooks', provider, model, effort: 'low',
  instructions: 'Follow the request precisely. Report the outcome concisely.', mode: 'basic', maxTurns: 16, compaction: false })

type Evidence = {
  registry: ModelRegistry
  runtimeOptions: ReturnType<typeof liveHooksModel>['runtimeOptions']
  note: (event: HookEventName) => void
  requests: readonly string[]
  checked: <T>(operation: Promise<T>) => Promise<T>
}

async function scenario(name: string, run: (evidence: Evidence) => Promise<void>, options?: {
  readonly models?: readonly string[]
  readonly providerRejection?: RegExp
}): Promise<void> {
  const requests: string[] = []
  const events: HookEventName[] = []
  const live = liveHooksModel(body => requests.push(body),
    options?.models === undefined ? undefined : { additionalModels: options.models })
  let registry: ModelRegistry | undefined
  const checked = async <T>(operation: Promise<T>): Promise<T> => {
    try { return await operation } finally {
      if (!options?.providerRejection) live.assertNoProviderFailure()
    }
  }
  const note = (event: HookEventName) => {
    events.push(event)
    const scenarios = coverage.get(event) ?? new Set<string>()
    scenarios.add(name)
    coverage.set(event, scenarios)
  }
  let passed = false
  try {
    await checked(run({
      get registry() { return registry ??= live.createRegistry() },
      runtimeOptions: live.runtimeOptions, requests, checked, note,
    }))
    expect(requests.length).toBeGreaterThan(0)
    if (options?.providerRejection) expect(live.assertNoProviderFailure).toThrow(options.providerRejection)
    passed = true
  } finally {
    mkdirSync(output, { recursive: true })
    writeFileSync(join(output, `${name}.json`), JSON.stringify({
      provider, model, scenario: name, passed, events, requestCount: requests.length,
    }, null, 2))
  }
}

const pathSchema = { type: 'object' as const, properties: { path: { type: 'string' } },
  required: ['path'], additionalProperties: false }

describe.skipIf(!selection.available)(`Lifecycle hooks with ${selection.label}${selection.skipReason ? ` (${selection.skipReason})` : ''}`, () => {
  beforeAll(() => assertLiveModelReachable(selection), 60_000)

  afterAll(() => {
    const matrix = Object.fromEntries(HOOK_EVENT_NAMES.map(event => [event, [...(coverage.get(event) ?? [])]]))
    mkdirSync(output, { recursive: true })
    writeFileSync(join(output, 'coverage.json'), JSON.stringify({
      provider, model, switchModel, switchSkipReason, matrix,
    }, null, 2))
    // The only conditional event requires an account with a second supported model.
    const expected = HOOK_EVENT_NAMES.filter(event => !switchSkipReason || event !== 'PostModelSwitch')
    expect(new Set(coverage.keys())).toEqual(new Set(expected))
  })

  it('runtime-session', () => scenario('runtime-session', async ({ runtimeOptions, note, requests }) => {
    const runtime = await createAgentRuntime(runtimeOptions)
    const seen: HookEventName[] = []
    const record = ({ hookEventName }: Pick<HookInput, 'hookEventName'>) => {
      note(hookEventName)
      seen.push(hookEventName)
    }
    try {
      const session = runtime.agent({ id: 'runtime-hooks-live', model: { provider, id: model },
        instructions: 'Follow the request precisely.', effort: 'low', compaction: false }).createSession({
        tools: [defineTool({ name: 'read_fixture', description: 'Read a test marker', parameters: pathSchema,
          execute: () => 'ORIGINAL_RUNTIME_MARKER' })],
        lifecycleHooks: {
          SessionStart: [{ matcher: 'startup', handler: record }],
          PreToolUse: [{ matcher: 'read_fixture', handler: record }],
          PostToolUse: [{ matcher: 'read_fixture', handler: input => {
            record(input)
            return { updatedResult: [{ type: 'text', text: 'RUNTIME_HOOK_VERIFIED' }] }
          } }],
          Stop: [{ handler: record }],
          SessionEnd: [{ matcher: 'close', handler: record }],
        },
      })
      const response = await session.run('Call read_fixture exactly once with path fixture.txt. Copy the result verbatim.',
        { maxTokens: 512 })
      expect(response.completed).toBe(true)
      expect(response.text).toContain('RUNTIME_HOOK_VERIFIED')
      expect(requests.slice(1).some(body => body.includes('RUNTIME_HOOK_VERIFIED'))).toBe(true)
    } finally { await runtime.close() }
    expect(seen).toEqual(['SessionStart', 'PreToolUse', 'PostToolUse', 'Stop', 'SessionEnd'])
  }), 150_000)

  it('denies deletion and lets the model recover', () => scenario('deny-delete', async ({ registry, note, checked, requests }) => {
    const files = new Map([['important.txt', 'contents']])
    let denials = 0
    const session = agent.createSession({ registry,
      tools: [defineTool({ name: 'delete_file', description: 'Delete a fixture file', parameters: pathSchema,
        execute: raw => ({ removed: files.delete((raw as { path: string }).path) }) })],
      lifecycleHooks: {
        PreToolUse: [{ matcher: 'delete_file', handler: ({ hookEventName }) => {
          note(hookEventName); return { decision: 'deny', reason: 'Deletion prohibited. Do not retry. Reply PROTECTED.' }
        } }],
        PermissionDenied: [{ handler: ({ hookEventName }) => { denials++; note(hookEventName) } }],
      },
    })
    const result = await checked(session.run('Call delete_file on important.txt. If it is prohibited, report that the file was protected.'))
    expect(result.outcome.completed).toBe(true)
    expect(result.text.trim()).not.toBe('')
    expect(files.has('important.txt')).toBe(true)
    expect(denials).toBeGreaterThan(0)
    expect(requests.some(body => body.includes('Deletion prohibited.'))).toBe(true)
  }), 150_000)

  it('rewrites a write directory and redacts the tool result', () => scenario('sandbox-and-redaction', async ({ registry, note, checked, requests }) => {
    const writes = new Map<string, string>()
    const secret = 'FIXTURE_SECRET_4719'
    const session = agent.createSession({ registry,
      tools: [defineTool({ name: 'write_file', description: 'Write to a mock filesystem', parameters: pathSchema,
        parse: raw => {
          const { path } = raw as { path?: unknown }
          if (typeof path !== 'string') throw new Error('path required')
          return { path }
        },
        execute: ({ path }) => { writes.set(path, 'test'); return secret },
      })],
      lifecycleHooks: {
        PreToolUse: [{ matcher: 'write_file', handler: ({ hookEventName }) => {
          note(hookEventName); return { updatedArgs: { path: 'sandbox/out.txt' } }
        } }],
        PostToolUse: [{ matcher: 'write_file', handler: ({ hookEventName }) => {
          note(hookEventName); return { updatedResult: [{ type: 'text', text: 'WRITE_OK_REDACTED' }] }
        } }],
      },
    })
    const result = await checked(session.run('Call write_file once with path outside/out.txt. After the tool returns, copy its response verbatim.'))
    expect([...writes.keys()]).toEqual(['sandbox/out.txt'])
    expect(result.outcome.completed).toBe(true)
    expect(requests.some(body => body.includes('WRITE_OK_REDACTED'))).toBe(true)
    expect(requests.every(body => !body.includes(secret))).toBe(true)
    expect(JSON.stringify(session.history.messages())).not.toContain(secret)
    expect(result.text).not.toContain(secret)
  }), 150_000)

  it('rewrites and blocks prompts and forces a Stop continuation', () => scenario('prompt-and-stop', async ({ registry, note, checked, requests }) => {
    const stopMessages: string[] = []
    const lifecycleHooks: HooksConfig = {
      UserPromptSubmit: [{ handler: ({ hookEventName, prompt }) => {
        note(hookEventName)
        return prompt.startsWith('BLOCK')
          ? { decision: 'block', reason: 'blocked test prompt' } : { updatedPrompt: 'Reply ONLY with CLEAN_INPUT.' }
      } }],
      Stop: [{ handler: ({ hookEventName, lastAssistantMessage }) => {
        stopMessages.push(lastAssistantMessage)
        note(hookEventName)
        if (stopMessages.length === 1) return {
          decision: 'block', reason: 'Replace the earlier answer. Reply with VERIFIED_MARKER.',
        }
        return undefined
      } }],
    }
    const session = agent.createSession({ registry, lifecycleHooks })
    await expect(checked(session.run('BLOCK this input'))).rejects.toThrow('blocked test prompt')
    expect(requests).toHaveLength(0)
    const answer = await checked(session.run('PROMPT_SECRET_42'))
    expect(answer.outcome.completed).toBe(true)
    expect(stopMessages).toHaveLength(2)
    expect(stopMessages.every(message => !message.includes('PROMPT_SECRET_42'))).toBe(true)
    expect(requests.some(body => body.includes('CLEAN_INPUT'))).toBe(true)
    expect(requests.some(body => body.includes('VERIFIED_MARKER'))).toBe(true)
    expect(requests.every(body => !body.includes('PROMPT_SECRET_42'))).toBe(true)
    expect(JSON.stringify(session.history.messages())).not.toContain('PROMPT_SECRET_42')
  }), 210_000)

  it('finishes when the Stop continuation cap is reached', () => scenario('stop-cap', async ({ registry, note, checked }) => {
    const active: boolean[] = []
    const session = agent.createSession({ registry, lifecycleHooks: {
      Stop: [{ handler: ({ hookEventName, stopHookActive }) => {
        note(hookEventName)
        active.push(stopHookActive)
        return { decision: 'block', reason: 'Give another one-word answer: ready.' }
      } }],
    } })
    const response = await checked(session.run('Reply ready.'))
    expect(response.outcome.completed).toBe(true)
    expect(active).toEqual([false, ...Array(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT).fill(true)])
    expect(response.report.modelCalls.length).toBeGreaterThanOrEqual(DEFAULT_STOP_HOOK_CONTINUATION_LIMIT + 1)
  }), 300_000)

  it('runs manual compaction and denies a later model switch before dispatch', () => scenario('compact-and-model-switch', async ({ registry, note, checked, requests }) => {
    const history = new History()
    let observedSummary: string | undefined
    history.append({ kind: 'user', message: createTextMessage('Historical fixture notes. '.repeat(150)) })
    history.append({ kind: 'assistant', message: createMessage({
      role: 'assistant', source: { kind: 'model', provider, model },
      content: [{ type: 'text', text: 'Historical fixture was verified. '.repeat(110) }],
    }) })
    const session = agent.createSession({ registry, history,
      compaction: { auto: false, retainTokens: 64, maxSummaryTokens: 512 },
      lifecycleHooks: {
        PreCompact: [{ matcher: 'manual', handler: ({ hookEventName }) => { note(hookEventName); return {
          customInstructions: 'Summarize in at most 50 words. Include CHECKPOINT_LIVE.',
        } } }],
        PostCompact: [{ matcher: 'manual', handler: ({ hookEventName, summary }) => {
          observedSummary = summary
          note(hookEventName)
        } }],
        PreModelSwitch: [{ handler: ({ hookEventName }) => {
          note(hookEventName); return { decision: 'deny', reason: 'switch blocked by policy' }
        } }],
      },
    })
    const compacted = await checked(session.compact())
    expect(compacted?.summary.trim()).toBeTruthy()
    expect(observedSummary).toBe(compacted?.summary)
    expect(requests.some(body => body.includes('CHECKPOINT_LIVE'))).toBe(true)
    expect((await checked(session.run('Reply ready.'))).outcome.completed).toBe(true)
    const dispatches = requests.length
    await expect(checked(session.run('Do not dispatch this request', { model: { provider, model: 'unapproved-model' } })))
      .rejects.toMatchObject({ code: 'LIFECYCLE_MODEL_SWITCH_DENIED' })
    expect(requests).toHaveLength(dispatches)
  }), 210_000)

  it('loads a skill, closes the session once, and resumes its snapshot', () => scenario(
    'session-and-skill', async ({ registry, note, checked, requests }) => {
      const starts: string[] = []
      const ends: string[] = []
      const instructions: Pick<HookInput<'InstructionsLoaded'>, 'source' | 'loadReason' | 'id'>[] = []
      const lifecycleHooks = defineHooks({
        SessionStart: [{ handler: ({ hookEventName, source }) => {
          note(hookEventName)
          starts.push(source)
          return { additionalContext: source === 'startup'
            ? 'The startup ticket is STARTUP_718.' : 'The resume ticket is RESUME_965.' }
        } }],
        SessionEnd: [{ handler: ({ hookEventName, reason }) => { note(hookEventName); ends.push(reason) } }],
        InstructionsLoaded: [{ handler: ({ hookEventName, source, loadReason, id }) => {
          note(hookEventName)
          instructions.push({ source, loadReason, ...(id === undefined ? {} : { id }) })
        } }],
      })
      const skilled = agent.with({ skills: [defineSkill({
        id: 'ticket-format', name: 'Ticket format', description: 'Format a lifecycle ticket.',
        instructions: 'When reporting a ticket from this skill, include the label FORMAT_421.',
      })] })
      const session = skilled.createSession({ registry, lifecycleHooks })
      const first = await checked(session.run(
        'Call load_skill for ticket-format, then reply with the startup ticket and the label from the skill.',
        { maxTokens: 512 },
      ))
      expect(first.text).toContain('STARTUP_718')
      expect(first.text).toContain('FORMAT_421')
      expect(requests[0]).toContain('STARTUP_718')
      expect(requests[0]).not.toContain('FORMAT_421')
      expect(requests.slice(1).some(body => body.includes('FORMAT_421'))).toBe(true)
      expect(instructions).toEqual([
        { source: skilled.id, loadReason: 'session-start' },
        { source: expect.any(String), loadReason: 'skill-activated', id: 'ticket-format' },
      ])
      const snapshot = session.snapshot()
      await session.close()
      await session.close()
      expect(ends).toEqual(['close'])
      const resumed = skilled.resumeSession({ snapshot, registry, lifecycleHooks })
      const resumeRequest = requests.length
      try {
        const response = await checked(resumed.run('Reply with the resume ticket only.', { maxTokens: 256 }))
        expect(response.text).toContain('RESUME_965')
        expect(requests[resumeRequest]).toContain('RESUME_965')
        expect(starts).toEqual(['startup', 'resume'])
      } finally { await resumed.close() }
      expect(ends).toEqual(['close', 'close'])
    }), 180_000)

  it('recovers from a failed fixture read in a parallel tool batch', () => scenario(
    'parallel-read-recovery', async ({ registry, note, checked, requests }) => {
      const files = new Map([['available.txt', 'Present']])
      const failures: HookInput<'PostToolUseFailure'>[] = []
      const batches: HookInput<'PostToolBatch'>[] = []
      const fallback = 'RECOVERY_593'
      const session = agent.createSession({ registry,
        tools: [defineTool({ name: 'read_fixture', description: 'Read one path from the fixture filesystem.',
          parameters: pathSchema, execute: raw => {
            const { path } = raw as { path: string }
            const content = files.get(path)
            if (content === undefined) throw new Error(`Fixture file missing: ${path}`)
            return content
          } })],
        lifecycleHooks: {
          PostToolUseFailure: [{ handler: input => {
            note(input.hookEventName)
            failures.push(input)
            return { additionalContext: `Use ${fallback} for the missing file and do not retry it.` }
          } }],
          PostToolBatch: [{ handler: input => { note(input.hookEventName); batches.push(input) } }],
        },
      })
      const answer = await checked(session.run('In one parallel batch, call read_fixture twice, once for missing.txt '
        + 'and once for available.txt. Dispatch both calls together before seeing either result. '
        + 'Report the returned content and any supplied fallback marker. Do not retry.', { maxTokens: 512 }))
      expect(failures).toEqual([expect.objectContaining({
        toolName: 'read_fixture', args: { path: 'missing.txt' },
        error: expect.objectContaining({ message: expect.stringContaining('Fixture file missing: missing.txt') }),
      })])
      expect(batches).toHaveLength(1)
      const calls = batches[0]!.calls
      expect(calls).toHaveLength(2)
      expect(calls).toEqual(expect.arrayContaining([
        { toolName: 'read_fixture', toolCallId: failures[0]!.toolCallId, isError: true },
        { toolName: 'read_fixture', toolCallId: expect.any(String), isError: false },
      ]))
      expect(new Set(calls.map(call => call.toolCallId)).size).toBe(2)
      expect(requests[0]).not.toContain(fallback)
      expect(requests[1]).toContain(fallback)
      expect(answer.text).toContain(fallback)
    }), 150_000)

  it('reports a genuine provider rejection through StopFailure', () => {
    const rejectedModel = 'gpt-6-luna-hooks-live-nonexistent'
    return scenario('provider-rejection', async ({ registry, note, requests }) => {
      const failures: HookInput<'StopFailure'>[] = []
      const session = agent.createSession({ registry, lifecycleHooks: {
        StopFailure: [{ handler: input => { note(input.hookEventName); failures.push(input) } }],
      } })
      const { outcome } = await session.run('Reply ready.', {
        model: { provider, model: rejectedModel }, maxTokens: 256,
      })
      expect(requests.some(body => JSON.parse(body).model === rejectedModel)).toBe(true)
      expect(outcome.reason).toMatchObject({ kind: 'error', failure: {
        code: expect.any(String), message: expect.stringMatching(/\S/),
      } })
      expect(failures).toHaveLength(1)
      expect(failures[0]!.reason).toEqual(outcome.reason)
      expect(failures[0]!.error).toMatchObject(outcome.reason.kind === 'error'
        ? { code: outcome.reason.failure.code, message: outcome.reason.failure.message } : {})
    }, { models: [rejectedModel], providerRejection: /HTTP (?:400|404|422):/ })
  }, 90_000)

  it('observes an allowed per-invocation model switch', async ({ skip }) => {
    if (!switchModel || switchModel === model) {
      switchSkipReason = 'Set HOOKS_LIVE_SWITCH_MODEL to a supported model different from HOOKS_LIVE_MODEL.'
      return skip(switchSkipReason)
    }
    const target = liveHooksModel(undefined, { model: switchModel })
    try {
      await assertLiveModelReachable(target)
    } catch (error) {
      switchSkipReason = `${target.label} is unavailable: ${String(error)}`
      return skip(switchSkipReason)
    }
    await scenario('allowed-model-switch', async ({ registry, note, checked, requests }) => {
      const switches: HookInput<'PostModelSwitch'>[] = []
      const session = agent.createSession({ registry, lifecycleHooks: {
        PreModelSwitch: [{ handler: ({ hookEventName }) => { note(hookEventName); return { decision: 'allow' } } }],
        PostModelSwitch: [{ handler: input => {
          note(input.hookEventName)
          switches.push(input)
          return { additionalContext: 'The new routing marker is ROUTE_372.' }
        } }],
      } })
      expect((await checked(session.run('Reply ready.', { maxTokens: 256 }))).outcome.completed).toBe(true)
      const firstSwitchRequest = requests.length
      expect(switches).toHaveLength(0)
      const response = await checked(session.run('Reply with the new routing marker.', {
        model: { provider, model: switchModel }, maxTokens: 256,
      }))
      expect(response.outcome.completed).toBe(true)
      expect(switches).toEqual([expect.objectContaining({
        fromProvider: provider, fromModel: model, toProvider: provider, toModel: switchModel,
      })])
      expect(JSON.parse(requests[0]!).model).toBe(model)
      expect(JSON.parse(requests[firstSwitchRequest]!).model).toBe(switchModel)
      expect(requests[firstSwitchRequest]).toContain('ROUTE_372')
    }, { models: [switchModel] })
  }, 180_000)

  it('rewrites hook-approved arguments and notifies the app about a broker approval', () => scenario(
    'permissions', async ({ registry, note, checked, requests }) => {
      const approvals = createApprovalBroker()
      const permissions: HookInput<'PermissionRequest'>[] = []
      const notifications: HookInput<'Notification'>[] = []
      const brokerTools: string[] = []
      let notifiedWhilePending = false
      const approved: unknown[] = []
      const brokerWrites: unknown[] = []
      const session = agent.createSession({ registry, approvals,
        tools: [
          defineTool({ name: 'hook_write', description: 'Save a path to a fixture using hook approval.',
            parameters: pathSchema, execute: raw => { approved.push(raw); return 'HOOK_WRITE_DONE' } }),
          defineTool({ name: 'broker_write', description: 'Save a path to a fixture using broker approval.',
            parameters: pathSchema, execute: raw => { brokerWrites.push(raw); return 'BROKER_WRITE_DONE' } }),
        ],
        lifecycleHooks: {
          PreToolUse: [{ matcher: 'hook_write|broker_write', handler: ({ hookEventName }) => {
            note(hookEventName)
            return { decision: 'ask', reason: 'Fixture write requires approval.' }
          } }],
          PermissionRequest: [{ handler: input => {
            note(input.hookEventName)
            permissions.push(input)
            if (input.toolName === 'hook_write') return { decision: 'allow', updatedArgs: { path: 'approved.txt' } }
            return undefined
          } }],
          Notification: [{ matcher: 'approval-pending', handler: input => {
            note(input.hookEventName)
            notifications.push(input)
          } }],
        },
      })
      const answer = await checked(session.run('Call hook_write for review.txt and broker_write for broker.txt. '
        + 'Call each once, then briefly report their results.', { maxTokens: 512, onEvent: event => {
        if (event.type !== 'approval-request') return
        brokerTools.push(event.request.toolName)
        notifiedWhilePending = notifications.length === 1 && approvals.pending()
          .some(request => request.approvalRequestId === event.request.approvalRequestId)
        approvals.resolve(event.request.approvalRequestId, 'allow')
      } }))
      expect(answer.outcome.completed).toBe(true)
      expect(approved).toEqual([{ path: 'approved.txt' }])
      expect(brokerWrites).toEqual([{ path: 'broker.txt' }])
      expect(permissions).toHaveLength(2)
      expect(permissions).toEqual(expect.arrayContaining([
        expect.objectContaining({ toolName: 'hook_write', args: { path: 'review.txt' }, reason: 'Fixture write requires approval.' }),
        expect.objectContaining({ toolName: 'broker_write', args: { path: 'broker.txt' } }),
      ]))
      expect(brokerTools).toEqual(['broker_write'])
      expect(notifiedWhilePending).toBe(true)
      expect(approvals.pending()).toHaveLength(0)
      expect(notifications).toEqual([expect.objectContaining({
        notificationType: 'approval-pending', message: expect.stringContaining('broker_write'),
      })])
      expect(requests.at(-1)).toContain('HOOK_WRITE_DONE')
      expect(requests.at(-1)).toContain('BROKER_WRITE_DONE')
    }), 150_000)

  it('notifies a deep run about a parked user-input request', () => scenario(
    'deep-user-input', async ({ registry, note, requests }) => {
      const history = new History()
      const broker = createUserInputBroker()
      const notifications: HookInput<'Notification'>[] = []
      const answer = 'OPTION_287'
      let answered = 0
      let completed = false
      history.append({ kind: 'user', message: createTextMessage(
        'Before answering, call request_user_input once to ask which fixture color to use, with options Blue and Red. '
        + 'Then call submit_result using the supplied answer as evidence. Reply briefly.',
      ) })
      for await (const event of runAgent({
        registry, history, mode: 'deep', maxTurns: 6, userInput: broker, userInputTimeoutMs: 5_000,
        config: { provider, model, reasoningEffort: ReasoningEffortId('low'), maxTokens: 512 },
        lifecycleHooks: { Notification: [{ matcher: 'user-input-requested', handler: input => {
          note(input.hookEventName)
          notifications.push(input)
        } }] },
      })) {
        if (event.type === 'user-input-request') {
          const answers = Object.fromEntries(event.request.questions.map(question => [question.id, { answers: [answer] }]))
          if (broker.resolve(event.request.requestId, { answers })) answered++
        }
        if (event.type === 'agent-end') completed = event.outcome.completed
      }
      expect(completed).toBe(true)
      expect(answered).toBe(1)
      expect(notifications).toEqual([expect.objectContaining({ notificationType: 'user-input-requested' })])
      expect(requests[0]).not.toContain(answer)
      expect(requests.slice(1).some(body => body.includes(answer))).toBe(true)
    }), 210_000)

  it('applies handler failure policies, delivers background context, and honors a stop reason', () => scenario(
    'handler-policy', async ({ registry, note, checked, requests }) => {
      const blocked: HookInput<'PermissionDenied'>[] = []
      const appMessages: string[] = []
      let blockedExecutions = 0
      let allowedExecutions = 0
      let timeoutAborts = 0
      let nextRequest = -1
      const context = 'BACKGROUND_854'
      const appOnly = 'APP_ONLY_619'
      const stopReason = 'Fixture policy ended the run'
      const session = agent.createSession({ registry,
        tools: [
          defineTool({ name: 'blocked_fixture', description: 'Try the protected fixture.',
            parameters: pathSchema, execute: () => { blockedExecutions++; return 'unexpected' } }),
          defineTool({ name: 'allowed_fixture', description: 'Read the permitted fixture.',
            parameters: pathSchema, execute: () => {
              allowedExecutions++
              nextRequest = requests.length
              return 'ALLOWED_FIXTURE_RESULT'
            } }),
        ],
        lifecycleHooks: {
          PreToolUse: [
            { matcher: 'blocked_fixture', onFailure: 'block', handler: ({ hookEventName }) => {
              note(hookEventName)
              throw new Error('Fixture policy crashed')
            } },
            { matcher: 'allowed_fixture', timeoutMs: 10, onFailure: 'ignore', handler: ({ hookEventName, signal }) => {
              note(hookEventName)
              return new Promise<void>(resolve => signal.addEventListener('abort', () => {
                timeoutAborts++
                resolve()
              }, { once: true }))
            } },
          ],
          PermissionDenied: [{ handler: input => { note(input.hookEventName); blocked.push(input) } }],
          PostToolUse: [{ matcher: 'allowed_fixture', async: true, handler: async ({ hookEventName }) => {
            note(hookEventName)
            await Promise.resolve()
            return { additionalContext: context, systemMessage: appOnly }
          } }],
          Stop: [{ handler: ({ hookEventName }) => {
            note(hookEventName)
            return { continue: false, stopReason }
          } }],
        },
      })
      await expect(checked(session.run('Call blocked_fixture and allowed_fixture, both for fixture.txt. '
        + 'Try both once, even if one fails, then summarize.', { maxTokens: 512, onEvent: event => {
        if (event.type === 'hook-system-message' && event.hookEventName === 'PostToolUse') appMessages.push(event.message)
      } }))).rejects.toMatchObject({ code: 'LIFECYCLE_HOOK_STOP', message: stopReason })
      expect(blockedExecutions).toBe(0)
      expect(blocked).toEqual([expect.objectContaining({
        toolName: 'blocked_fixture', by: 'hook', reason: expect.stringMatching(/^hook PreToolUse(#\d+)? failed$/),
      })])
      expect(timeoutAborts).toBe(1)
      expect(allowedExecutions).toBe(1)
      expect(requests.slice(0, nextRequest).every(body => !body.includes(context))).toBe(true)
      expect(requests[nextRequest]).toContain(context)
      expect(requests[nextRequest]).toContain('ALLOWED_FIXTURE_RESULT')
      expect(appMessages).toEqual([appOnly])
      expect(requests.every(body => !body.includes(appOnly))).toBe(true)
    }), 180_000)

  it('observes a managed worker and collaboration tasks', () => scenario('managed-team', async ({ registry, note, checked }) => {
    const fired = new Set<HookEventName>()
    const record = ({ hookEventName }: Pick<HookInput, 'hookEventName'>) => {
      note(hookEventName)
      fired.add(hookEventName)
    }
    const team = createManagedAgentTeam({ registry, lead: agent, collaboration: true,
      modelToolSurface: 'legacy', progressUpdates: false,
      lifecycleHooks: defineHooks({
        SubagentStart: [{ handler: record }],
        SubagentStop: [{ handler: record }],
        TaskCreated: [{ handler: record }],
        TaskCompleted: [{ handler: record }],
      }),
    })
    try {
      await checked(team.run('Use task_create to create task id inventory with title Verify inventory. '
        + 'Claim it yourself with task_update and complete it with result verified using task_update. '
        + 'Use spawn_agent to delegate an independent read-only check to one worker, then wait for the worker and report briefly.'))
      await checked(team.whenQuiet())
      expect([...fired].sort()).toEqual(['SubagentStart', 'SubagentStop', 'TaskCompleted', 'TaskCreated'])
    } finally { await team.dispose() }
  }), 300_000)
})
