import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { expect, it, vi } from 'vitest'
import { HOOK_EVENT_NAMES, type HookEventName, type HookInput, type HookHandler } from '@alvin0/ai-agent-sdk-core/agent'
import { loadHooksSettings } from '../../packages/hooks-node/src/index.ts'
import { answer, CollaborationAdapter, managed } from './collaboration-support.ts'

const message = { role: 'user', content: [{ type: 'text', text: 'hello' }] }
const tool = { toolName: 'read', toolCallId: 'call', parentCallId: 'outer', args: { camelKey: 1 } }
const wireTool = { tool_name: 'read', tool_use_id: 'call', parent_tool_use_id: 'outer', tool_input: tool.args }
const error = { message: 'failed', code: 'TEST_FAILURE' }
const ok = { isError: false, content: [] }
const failed = { isError: true, content: [] }
const reason = { kind: 'completed' }
const failure = { kind: 'error', failure: error }
const route = { fromProvider: 'one', fromModel: 'first', toProvider: 'two', toModel: 'second' }
const wireRoute = { from_provider: 'one', from_model: 'first', to_provider: 'two', to_model: 'second' }
const task = { taskId: 'id', subject: 'research', assignee: 'reader' }
const wireTask = { task_id: 'id', task_subject: 'research', assignee: 'reader' }
const stop = { lastAssistantMessage: 'done', stopHookActive: false }
const wireStop = { last_assistant_message: 'done', stop_hook_active: false }
const cases = {
  SessionStart: [{ source: 'startup' }, { source: 'startup' }],
  SessionEnd: [{ reason: 'close' }, { reason: 'close' }],
  UserPromptSubmit: [{ prompt: 'hello', message }, { prompt: 'hello', message }],
  PreToolUse: [{ ...tool, rawArguments: '{}' }, { ...wireTool, raw_arguments: '{}' }],
  PermissionRequest: [{ ...tool, reason: 'ask' }, { ...wireTool, reason: 'ask' }],
  PermissionDenied: [{ ...tool, reason: 'no', by: 'hook' }, { ...wireTool, reason: 'no', by: 'hook' }],
  PostToolUse: [{ ...tool, result: ok, durationMs: 5 }, { ...wireTool, tool_response: ok, duration_ms: 5 }],
  PostToolUseFailure: [{ ...tool, result: failed, durationMs: 6, error }, { ...wireTool, tool_response: failed, duration_ms: 6, error }],
  PostToolBatch: [{ calls: [{ toolName: 'read', toolCallId: 'call', isError: false }] },
    { tool_calls: [{ tool_name: 'read', tool_use_id: 'call', is_error: false }] }],
  Stop: [{ ...stop, reason }, { ...wireStop, reason }],
  StopFailure: [{ error, reason: failure }, { error, reason: failure }],
  PreCompact: [{ trigger: 'manual' }, { trigger: 'manual', custom_instructions: null }],
  PostCompact: [{ trigger: 'manual', summary: 'short' }, { trigger: 'manual', summary: 'short', compact_summary: 'short' }],
  SubagentStart: [{ task: 'read' }, { task: 'read' }],
  SubagentStop: [stop, wireStop],
  TaskCreated: [{ ...task, description: 'details' }, { ...wireTask, task_description: 'details' }],
  TaskCompleted: [task, wireTask],
  InstructionsLoaded: [{ source: 'file', loadReason: 'lazy', id: 'id' }, { source: 'file', load_reason: 'lazy', id: 'id' }],
  PreModelSwitch: [route, wireRoute],
  PostModelSwitch: [route, wireRoute],
  Notification: [{ notificationType: 'budget-warning', message: 'warn' }, { notification_type: 'budget-warning', message: 'warn' }],
} satisfies Record<HookEventName, [object, object]>

function recorder() {
  mkdirSync(resolve('target'), { recursive: true })
  const cwd = mkdtempSync(resolve('target', 'hook-wire-'))
  const file = join(cwd, 'records')
  const bodies: unknown[] = []
  const command = { type: 'command', command: process.execPath, args: ['-e',
    "const fs = require('node:fs'); fs.appendFileSync('records', fs.readFileSync(0, 'utf8').trim() + '\\n')"] }
  const http = { type: 'http', url: 'https://offline.invalid/hook' }
  const hooks = Object.fromEntries(HOOK_EVENT_NAMES.map(event => [event, [{ hooks: [command, http] }]]))
  writeFileSync(join(cwd, 'settings.json'), JSON.stringify({ hooks }))
  const config = loadHooksSettings({ projectDir: cwd, files: ['settings.json'] })
  const fetch = vi.spyOn(globalThis, 'fetch').mockImplementation(async (_, init) => {
    bodies.push(JSON.parse(String(init?.body)))
    return new Response('{}')
  })
  return {
    cwd,
    async record(input: HookInput) {
      const entries = config[input.hookEventName] ?? []
      expect(entries).toHaveLength(2)
      for (const entry of entries) await (entry.handler as HookHandler)(input)
    },
    check(expected: unknown[]) {
      expect(bodies).toStrictEqual(expected)
      expect(readFileSync(file, 'utf8').trim().split('\n').map(line => JSON.parse(line))).toStrictEqual(expected)
    },
    close() { fetch.mockRestore(); rmSync(cwd, { recursive: true, force: true }) },
  }
}

it('sends exactly the baseline fields over command stdin and HTTP for every lifecycle event', async () => {
  const sink = recorder()
  const expected = []
  try {
    for (const hookEventName of HOOK_EVENT_NAMES) {
      const [fields, wire] = cases[hookEventName]
      await sink.record({ hookEventName, signal: new AbortController().signal, conversationId: 'session',
        runId: 'run', turn: 2, step: 3, agentId: 'reader', agentType: 'worker', ...fields } as HookInput)
      expected.push({ cwd: sink.cwd, hook_event_name: hookEventName, session_id: 'session', run_id: 'run',
        turn: 2, step: 3, agent_id: 'reader', agent_type: 'worker', ...wire })
    }
    sink.check(expected)
  } finally { sink.close() }
})

it.each(['Stop', 'SubagentStop'] as const)('publishes both worker gates on each %s continuation', async blocker => {
  const sink = recorder()
  const handler = async (input: HookInput<'Stop'> | HookInput<'SubagentStop'>) => {
    await sink.record(input)
    if (input.hookEventName === blocker && !input.stopHookActive) return { decision: 'block' as const, reason: 'continue' }
    return undefined
  }
  const team = managed(new CollaborationAdapter((_, round) => answer('answer-' + round)), {
    lifecycleHooks: { Stop: [{ handler }], SubagentStop: [{ handler }] },
  })
  try {
    await team.spawn({ name: 'reader', task: 'read' })
    await team.whenQuiet()
    sink.check([false, true].flatMap((active, i) => {
      const fields = { cwd: sink.cwd, session_id: expect.any(String), run_id: expect.any(String), turn: 1, step: i + 1,
        last_assistant_message: 'answer-' + (i + 1), stop_hook_active: active }
      return [
        { ...fields, hook_event_name: 'Stop', reason, agent_type: 'worker', agent_id: 'reader' },
        { ...fields, hook_event_name: 'SubagentStop', agent_type: 'worker', agent_id: 'reader' },
      ]
    }))
  } finally { await team.dispose(); sink.close() }
})

it('sends a single inactive worker stop if startup is blocked before the first model call', async () => {
  const sink = recorder()
  const team = managed(new CollaborationAdapter(), { lifecycleHooks: {
    SubagentStart: [{ handler: () => ({ decision: 'block', reason: 'blocked' }) }],
    SubagentStop: [{ handler: input => sink.record(input) }],
  } })
  try {
    await team.spawn({ name: 'reader', task: 'read' })
    await team.whenQuiet()
    sink.check([{ cwd: sink.cwd, hook_event_name: 'SubagentStop', agent_id: 'reader', agent_type: 'worker',
      session_id: expect.any(String), run_id: expect.any(String), last_assistant_message: '', stop_hook_active: false }])
  } finally { await team.dispose(); sink.close() }
})
