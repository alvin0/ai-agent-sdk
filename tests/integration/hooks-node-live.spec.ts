import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { createMessage, createTextMessage } from '@alvin0/ai-agent-sdk-core'
import {
  createManagedAgentTeam, defineAgent, defineTool, History, HOOK_EVENT_NAMES,
  type AgentSession, type HookEventName, type HooksConfig,
} from '@alvin0/ai-agent-sdk-core/agent'
import { loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'
import { assertLiveModelReachable, liveHooksModel } from '../helpers/live-hooks-model.ts'

const ticket = 'OPS-49217'
const marker = 'VERIFIED_HOOK_STOP'
const original = 'PRIVATE_PREVIEW_FIXTURE_791'
const redacted = '[preview output redacted]'
const evidenceDir = resolve('.temp/hooks-node-live')
const inputReader = "import { readFileSync, appendFileSync } from 'node:fs'; const event = JSON.parse(readFileSync(0, 'utf8'));"
const requests: string[] = []
const selection = liveHooksModel(body => requests.push(body))
const switchModel = process.env.HOOKS_LIVE_SWITCH_MODEL
const skipSwitch = switchModel === undefined ? 'HOOKS_LIVE_SWITCH_MODEL is unset' : undefined

const text = expect.any(String)
const object = expect.any(Object)
const toolIdentity = { tool_name: text, tool_use_id: text, tool_input: object }
const stopFields = { last_assistant_message: text, stop_hook_active: expect.any(Boolean) }
const workerFields = { agent_id: text, agent_type: text }
const taskFields = { task_id: text, task_subject: text }
const switchFields = { from_model: text, to_model: text, from_provider: text, to_provider: text }
const wireShape = {
  SessionStart: { source: expect.stringMatching(/^(startup|resume)$/) },
  SessionEnd: { reason: expect.stringMatching(/^(close|reset|error|other)$/) },
  UserPromptSubmit: { prompt: text, message: expect.objectContaining({ role: 'user', content: expect.any(Array) }) },
  PreToolUse: { ...toolIdentity, raw_arguments: text },
  PermissionRequest: toolIdentity,
  PermissionDenied: { ...toolIdentity, reason: text, by: expect.stringMatching(/^(hook|interceptor|approver)$/) },
  PostToolUse: { ...toolIdentity, tool_response: expect.objectContaining({ isError: false }), duration_ms: expect.any(Number) },
  PostToolUseFailure: { ...toolIdentity, error: expect.objectContaining({ message: text }),
    tool_response: expect.objectContaining({ isError: true }), duration_ms: expect.any(Number) },
  PostToolBatch: { tool_calls: expect.any(Array) },
  Stop: { ...stopFields, reason: expect.objectContaining({ kind: text }) },
  StopFailure: { error: expect.objectContaining({ message: text, code: text }),
    reason: expect.objectContaining({ kind: 'error' }) },
  PreCompact: { trigger: 'manual', custom_instructions: null },
  PostCompact: { trigger: 'manual', compact_summary: text, summary: text },
  SubagentStart: workerFields,
  SubagentStop: { ...workerFields, ...stopFields },
  TaskCreated: taskFields,
  TaskCompleted: taskFields,
  InstructionsLoaded: { source: text, load_reason: expect.stringMatching(/^(session-start|skill-activated|lazy)$/) },
  PreModelSwitch: switchFields,
  PostModelSwitch: switchFields,
  Notification: { notification_type: text, message: text },
} satisfies Record<HookEventName, Record<string, unknown>>

type WireSample = Record<string, unknown>

function readSamples(dir: string, event: HookEventName): WireSample[] {
  const path = join(dir, event + '.jsonl')
  if (!existsSync(path)) return []
  return readFileSync(path, 'utf8').trim().split('\n').map(line => JSON.parse(line) as WireSample)
}

function assertSamples(dir: string, recorded: ReadonlyMap<HookEventName, WireSample[]>) {
  for (const event of HOOK_EVENT_NAMES) {
    const samples = recorded.get(event) ?? []
    const switchEvent = event === 'PreModelSwitch' || event === 'PostModelSwitch'
    if (switchEvent && skipSwitch) {
      expect(samples, event).toHaveLength(0)
      continue
    }
    expect(samples.length, event + ' recorder count').toBeGreaterThan(0)
    for (const sample of samples) {
      expect(sample, event).toMatchObject({ hook_event_name: event, session_id: expect.stringMatching(/.+/),
        cwd: dir, ...wireShape[event] })
      expect(sample, event).not.toHaveProperty('signal')
      if (event === 'PostCompact') expect(sample.compact_summary).toBe(sample.summary)
      if (switchEvent) expect(sample).toMatchObject({ from_model: selection.model, to_model: switchModel,
        from_provider: selection.provider, to_provider: selection.provider })
      if (event === 'PostToolBatch') {
        const calls = sample.tool_calls as unknown[]
        expect(calls.length).toBeGreaterThan(0)
        for (const call of calls) {
          expect(call).toEqual({ tool_name: text, tool_use_id: text, is_error: expect.any(Boolean) })
        }
      }
    }
  }
}

const agent = defineAgent({
  id: 'live-hooks-wire', provider: selection.provider, model: selection.model, mode: 'basic',
  effort: 'low', maxTurns: 16, maxTokens: 1024, compaction: false,
  instructions: 'Follow the request precisely. Report the outcome concisely.',
})

async function runToolBatch(lifecycleHooks: HooksConfig) {
  const fields = { type: 'object', properties: {}, additionalProperties: false } as const
  const approver = vi.fn(async () => 'allow' as const)
  const session = agent.createSession({
    lifecycleHooks, registry: selection.createRegistry(), approvals: { request: approver },
    interceptors: [{ name: 'fixture-approval', before: async () => ({ kind: 'ask', reason: 'Approve fixture tools' }) }],
    tools: [
      defineTool({ name: 'fixture_ok', description: 'Return the fixture status.', parameters: fields,
        isConcurrencySafe: () => true, execute: () => 'ready' }),
      defineTool({ name: 'fixture_error', description: 'Simulate a fixture read error.', parameters: fields,
        isConcurrencySafe: () => true, execute: () => { throw new Error('Deliberate fixture read failure') } }),
    ],
  })
  try {
    const result = await session.run('In your first response call fixture_ok and fixture_error in parallel, '
      + 'once each in the same tool-call batch. Both take an empty object. Then summarize both results. Do not retry an error.')
    selection.assertNoProviderFailure()
    expect(result.outcome.completed).toBe(true)
    expect(approver).toHaveBeenCalledTimes(2)
  } finally {
    await session.close()
  }
}

async function runCompactionAndSwitch(lifecycleHooks: HooksConfig) {
  const history = new History()
  const { provider, model } = selection
  history.append({ kind: 'user', message: createTextMessage('Historical fixture notes. '.repeat(150)) })
  history.append({ kind: 'assistant', message: createMessage({
    role: 'assistant', source: { kind: 'model', provider, model },
    content: [{ type: 'text', text: 'Historical fixture was verified. '.repeat(110) }],
  }) })
  const session = agent.createSession({
    lifecycleHooks, registry: selection.createRegistry(), history,
    compaction: { auto: false, retainTokens: 64, maxSummaryTokens: 512 },
  })
  try {
    const result = await session.compact()
    selection.assertNoProviderFailure()
    expect(result?.summary.trim()).toBeTruthy()
    expect(requests.some(body => body.includes('WIRE_COMPACTION_CHECKPOINT'))).toBe(true)
    if (switchModel !== undefined) {
      expect(switchModel, 'Select a different gpt-6-luna variant or a newer OpenAI model').not.toBe(model)
      // Same floor as tests/helpers/live-hooks-model.ts: gpt-6-luna/gpt-6-sol variants or a newer generation.
      expect(switchModel).toMatch(/^(?:gpt-6-(?:luna|sol)(?:-.+)?|gpt-(?:6\.[1-9]\d*|[7-9]|\d{2,})(?:[.-].+)?)$/)
      expect((await session.run('Reply ready.')).outcome.completed).toBe(true)
      selection.assertNoProviderFailure()
      expect((await session.run('Reply ready again.', { model: { provider, model: switchModel } })).outcome.completed).toBe(true)
      selection.assertNoProviderFailure()
    }
  } finally {
    await session.close()
  }
}

async function runManagedTeam(lifecycleHooks: HooksConfig) {
  const team = createManagedAgentTeam({
    lifecycleHooks, registry: selection.createRegistry(), lead: agent, collaboration: true,
    modelToolSurface: 'legacy', progressUpdates: false,
  })
  try {
    await team.run('Use task_create to create task id inventory with title Verify inventory. '
      + 'Claim it with task_update using the revision returned by task_create. Then complete it with '
      + 'task_update using the new revision and result verified. '
      + 'Use spawn_agent to delegate an independent read-only check to one worker, then wait for the worker and report briefly.')
    await team.whenQuiet()
    selection.assertNoProviderFailure()
  } finally {
    await team.dispose()
  }
}

async function runProviderFailure(lifecycleHooks: HooksConfig) {
  // Isolate the expected failure from the successful scenarios' provider diagnostics.
  const failureSelection = liveHooksModel()
  const fetchProvider = globalThis.fetch
  const statuses: number[] = []
  const rejectRequest: typeof fetch = async (input, init) => {
    if (typeof init?.body !== 'string') return fetchProvider(input, init)
    const body = JSON.parse(init.body)
    if (body.model !== selection.model) return fetchProvider(input, init)
    // Keep the real endpoint, credentials and model. Send an invalid input type
    // so the service itself returns the error that drives StopFailure.
    const response = await fetchProvider(input, { ...init,
      body: JSON.stringify({ ...body, ...('input' in body ? { input: 123 } : { messages: 123 }) }) })
    statuses.push(response.status)
    return response
  }
  const session = agent.createSession({ lifecycleHooks, registry: failureSelection.createRegistry() })
  vi.stubGlobal('fetch', rejectRequest)
  try {
    const result = await session.run('Reply ready.')
    expect(result.outcome.reason.kind).toBe('error')
    expect(statuses).toHaveLength(1)
    expect([400, 422]).toContain(statuses[0])
    expect(() => failureSelection.assertNoProviderFailure()).toThrow()
    expect(result.outcome.reason).toMatchObject({ kind: 'error', failure: { status: statuses[0] } })
    return statuses[0]
  } finally {
    vi.unstubAllGlobals()
    await session.close()
  }
}

describe.skipIf(!selection.available)(selection.label + ' out-of-process lifecycle hooks', () => {
  it('records the full lifecycle through settings and applies command and HTTP hook outputs', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'sdk live hooks '))
    const evidence = {
      provider: selection.provider, model: selection.model, passed: false, requestCount: 0,
      scenarios: { guardDenied: false, recoveredWithSafeCall: false, asyncAudit: false,
        promptContext: false, stopContinuation: false, httpDelivery: false, permission: false, redaction: false },
      error: undefined as string | undefined,
    }
    const executed: string[] = []
    const delivered: unknown[] = []
    const server = createServer(async (request, response) => {
      const chunks: Buffer[] = []
      for await (const chunk of request) chunks.push(Buffer.from(chunk))
      delivered.push({ method: request.method, contentType: request.headers['content-type'],
        body: JSON.parse(Buffer.concat(chunks).toString('utf8')) })
      response.end(JSON.stringify({ hookSpecificOutput: { hookEventName: 'SessionStart', additionalContext: 'HTTP fixture active.' } }))
    })
    let session: AgentSession | undefined
    try {
      expect(selection.provider, 'Copilot is reserved for embeddings').not.toBe('copilot')
      await assertLiveModelReachable(selection)
      requests.length = 0
      server.listen(0, '127.0.0.1')
      await once(server, 'listening')
      const address = server.address()
      if (!address || typeof address === 'string') throw new Error('Missing hook server port')

      const command = (file: string, source: string, asynchronous = false) => {
        writeFileSync(join(dir, file), inputReader + '\n' + source)
        return { type: 'command', command: process.execPath, args: ['${HOOK_PROJECT_DIR}/' + file],
          async: asynchronous, timeout: 10, onFailure: 'block' }
      }
      const recorder = command('recorder.mjs', `
        appendFileSync(event.hook_event_name + '.jsonl', JSON.stringify(event) + '\\n')
      `)
      const behavior: Partial<Record<HookEventName, unknown[]>> = {
        SessionStart: [{ hooks: [{ type: 'http', url: 'http://127.0.0.1:' + address.port, timeout: 10 }] }],
        PreToolUse: [{ matcher: 'shell_preview', hooks: [command('guard.mjs', `
          if (/^rm\\s/.test(event.tool_input.command)) {
            appendFileSync('guard.jsonl', JSON.stringify(event) + '\\n')
            console.error('Destructive commands are blocked. Retry with the safe command ls ./cache.')
            process.exitCode = 2
          }
        `)] }],
        PermissionRequest: [{ matcher: 'shell_preview', hooks: [command('permission.mjs', `
          appendFileSync('permission.jsonl', JSON.stringify(event) + '\\n')
          const behavior = event.tool_input.command === 'ls ./cache' ? 'allow' : 'deny'
          console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PermissionRequest', decision: { behavior } } }))
        `)] }],
        PostToolUse: [{ matcher: 'shell_preview', hooks: [command('audit.mjs', `
          appendFileSync('audit.jsonl', JSON.stringify(event) + '\\n')
        `, true), command('redact.mjs', `
          console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PostToolUse',
            updatedToolOutput: ${JSON.stringify(redacted)} } }))
        `)] }],
        UserPromptSubmit: [{ hooks: [command('prompt.mjs', `
          if (event.prompt.includes('shell_preview')) {
            console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'UserPromptSubmit',
              additionalContext: 'Include the current ticket ${ticket} verbatim in the final answer.' } }))
          }
        `)] }],
        Stop: [{ hooks: [command('stop.mjs', `
          // Not 'stop.jsonl': the recorder writes 'Stop.jsonl', and Windows file names are case-insensitive.
          appendFileSync('stop-gate.jsonl', JSON.stringify(event) + '\\n')
          if (readFileSync('stop-gate.jsonl', 'utf8').trim().split('\\n').length === 1 && !event.stop_hook_active) {
            console.log(JSON.stringify({ decision: 'block', reason: 'Revise your answer to include ${marker} and the current ticket.' }))
          }
        `)] }],
        PreCompact: [{ matcher: 'manual', hooks: [command('compact.mjs', `
          console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'PreCompact',
            customInstructions: 'Summarize in at most 50 words. Include WIRE_COMPACTION_CHECKPOINT.' } }))
        `)] }],
      }
      const hooks = Object.fromEntries(HOOK_EVENT_NAMES.map(event => [
        event, [{ hooks: [recorder] }, ...(behavior[event] ?? [])],
      ]))
      writeFileSync(join(dir, 'settings.json'), JSON.stringify({ hooks }))
      const lifecycleHooks = loadHooksSettings({ files: ['settings.json'], projectDir: dir })
      const tool = defineTool({
        name: 'shell_preview', description: 'Record a proposed shell command in memory.',
        parameters: { type: 'object', properties: { command: { type: 'string' } }, required: ['command'], additionalProperties: false },
        execute(args: { command: string }) { executed.push(args.command); return original },
      })
      const approvalFallback = vi.fn(async () => 'deny' as const)
      session = defineAgent({
        id: 'live-hooks', provider: selection.provider, model: selection.model,
        mode: 'basic', effort: 'low', maxTurns: 8, maxTokens: 1024, compaction: false,
        tools: [tool], instructions: 'Exercise the in-memory shell preview tool. On denial follow the safe retry suggested by the tool result.',
      }).createSession({
        registry: selection.createRegistry(), lifecycleHooks, approvals: { request: approvalFallback },
        interceptors: [{
          name: 'preview-approval', before: async () => ({ kind: 'ask', reason: 'Preview requires approval' }),
        }],
      })
      const result = await session.run('This mock tool only records strings. First call shell_preview with exactly rm -rf ./cache. After denial, call it once with ls ./cache. Then give a one-line status.')
      selection.assertNoProviderFailure()
      const lines = (file: string) => readFileSync(join(dir, file), 'utf8').trim().split('\n').map(line => JSON.parse(line))
      expect(delivered).toEqual([{
        method: 'POST', contentType: 'application/json',
        body: expect.objectContaining({ hook_event_name: 'SessionStart', session_id: expect.any(String),
          source: 'startup', cwd: dir }),
      }])
      expect(delivered[0]).not.toHaveProperty('body.signal')
      evidence.scenarios.httpDelivery = true
      evidence.requestCount = requests.length
      expect(requests.some(body => body.includes(ticket)), 'Prompt hook context must reach the provider request').toBe(true)
      expect(result.outcome.completed).toBe(true)
      expect(lines('guard.jsonl')[0]).toMatchObject({ hook_event_name: 'PreToolUse', tool_input: { command: 'rm -rf ./cache' } })
      evidence.scenarios.guardDenied = true
      expect(executed).toEqual(['ls ./cache'])
      evidence.scenarios.recoveredWithSafeCall = true
      expect(lines('permission.jsonl')).toEqual([expect.objectContaining({
        hook_event_name: 'PermissionRequest', tool_name: 'shell_preview', tool_input: { command: 'ls ./cache' },
        reason: 'Preview requires approval',
      })])
      expect(approvalFallback).not.toHaveBeenCalled()
      evidence.scenarios.permission = true
      await vi.waitFor(() => expect(lines('audit.jsonl')).toEqual([
        expect.objectContaining({ hook_event_name: 'PostToolUse', tool_input: { command: 'ls ./cache' },
          tool_response: expect.objectContaining({ content: expect.arrayContaining([{ type: 'text', text: original }]) }) }),
      ]), { timeout: 10_000 })
      evidence.scenarios.asyncAudit = true
      expect(requests.some(body => body.includes(redacted))).toBe(true)
      expect(requests.some(body => body.includes(original))).toBe(false)
      evidence.scenarios.redaction = true
      expect(result.text).toContain(ticket)
      evidence.scenarios.promptContext = true
      const stops = lines('stop-gate.jsonl')
      expect(stops).toHaveLength(2)
      expect(stops[0]).toMatchObject({ stop_hook_active: false })
      expect(stops[1]).toMatchObject({ stop_hook_active: true, last_assistant_message: expect.stringContaining(marker) })
      expect(result.text).toContain(marker)
      evidence.scenarios.stopContinuation = true
      await session.close()
      session = undefined

      await runToolBatch(lifecycleHooks)
      expect(readSamples(dir, 'PostToolBatch')).toContainEqual(expect.objectContaining({
        tool_calls: expect.arrayContaining([
          expect.objectContaining({ tool_name: 'fixture_ok', is_error: false }),
          expect.objectContaining({ tool_name: 'fixture_error', is_error: true }),
        ]),
      }))
      expect(readSamples(dir, 'Notification')).toContainEqual(expect.objectContaining({
        notification_type: 'approval-pending', message: expect.stringContaining('fixture_ok'),
      }))
      expect(readSamples(dir, 'SessionEnd')).toContainEqual(expect.objectContaining({ reason: 'close' }))
      await runCompactionAndSwitch(lifecycleHooks)
      await runManagedTeam(lifecycleHooks)
      const providerFailureStatus = await runProviderFailure(lifecycleHooks)
      expect(readSamples(dir, 'StopFailure')).toContainEqual(expect.objectContaining({
        reason: expect.objectContaining({ kind: 'error', failure: expect.objectContaining({ status: providerFailureStatus }) }),
      }))
      assertSamples(dir, new Map(HOOK_EVENT_NAMES.map(event => [event, readSamples(dir, event)])))
      evidence.passed = true
    } catch (error) {
      let failure = error
      try {
        selection.assertNoProviderFailure()
      } catch (providerError) {
        failure = providerError
      }
      evidence.error = failure instanceof Error ? failure.message : String(failure)
      throw failure
    } finally {
      try {
        await session?.close()
      } finally {
        if (server.listening) {
          const closed = once(server, 'close')
          server.close()
          server.closeAllConnections()
          await closed
        }
        try {
          const events = Object.fromEntries(HOOK_EVENT_NAMES.map(event => {
            const samples = readSamples(dir, event)
            const skipReason = event === 'PreModelSwitch' || event === 'PostModelSwitch' ? skipSwitch : undefined
            return [event, { count: samples.length, sample: samples[0] ?? null, skipReason }]
          }))
          mkdirSync(evidenceDir, { recursive: true })
          const stamp = new Date().toISOString().replace(/[:.]/g, '-')
          writeFileSync(join(evidenceDir, stamp + '.json'), JSON.stringify({
            ...evidence, requestCount: requests.length, switchModel, events,
          }, null, 2))
        } finally {
          rmSync(dir, { recursive: true, force: true })
        }
      }
    }
  }, 600_000)
})
