import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createTextMessage } from '@alvin0/ai-agent-sdk-core'
import { HOOK_EVENT_NAMES, type HookEventName, type HookInput, type HookOutput } from '@alvin0/ai-agent-sdk-core/agent'
import { expect, it } from 'vitest'
import { commandHook } from '../src/index.ts'

type Fixture<E extends HookEventName> = {
  input: Omit<HookInput<E>, 'hookEventName' | 'signal'>
  wire: Record<string, unknown>
  response: Record<string, unknown>
  output: HookOutput<E>
}

const call = {
  toolName: 'preview', toolCallId: 'call-1' as HookInput<'PreToolUse'>['toolCallId'],
  parentCallId: 'parent-1' as HookInput<'PreToolUse'>['toolCallId'], args: { nestedKey: 'preserved' },
}
const wireCall = {
  tool_name: 'preview', tool_use_id: 'call-1', parent_tool_use_id: 'parent-1',
  tool_input: { nestedKey: 'preserved' },
}
const message = createTextMessage('Inspect the fixture.')
const success = { isError: false, value: { aKey: 1 }, content: [{ type: 'text', text: 'raw' }] } as const
const error = { code: 'FIXTURE_ERROR', message: 'fixture failed' }
const failure = { isError: true, error, content: [{ type: 'text', text: 'failed' }] } as const
const completion = { lastAssistantMessage: 'done', reason: { kind: 'completed' }, stopHookActive: true } as const
const wireCompletion = { last_assistant_message: 'done', reason: { kind: 'completed' }, stop_hook_active: true }
const failedReason = { kind: 'error', failure: { ...error, status: 400 } } as const
const binding = { fromModel: 'previous', toModel: 'next', fromProvider: 'p1', toProvider: 'p2' }
const wireBinding = { from_model: 'previous', to_model: 'next', from_provider: 'p1', to_provider: 'p2' }
const block = { decision: 'block', reason: 'try again' } as const
const context = { additionalContext: 'fixture context' }
const specific = (hookEventName: HookEventName, fields: Record<string, unknown>) =>
  ({ hookSpecificOutput: { hookEventName, ...fields } })

const fixtures = {
  SessionStart: {
    input: { source: 'startup' }, wire: { source: 'startup' },
    response: specific('SessionStart', context), output: context,
  },
  SessionEnd: {
    input: { reason: 'close' }, wire: { reason: 'close' },
    response: { systemMessage: 'closed' }, output: { systemMessage: 'closed' },
  },
  UserPromptSubmit: {
    input: { prompt: 'Inspect the fixture.', message }, wire: { prompt: 'Inspect the fixture.', message },
    response: { ...block, ...specific('UserPromptSubmit', { ...context, updatedPrompt: 'review' }) },
    output: { ...block, ...context, updatedPrompt: 'review' },
  },
  // This response is the unmodified Claude Code PreToolUse denial format.
  PreToolUse: {
    input: { ...call, rawArguments: '{"nestedKey":"preserved"}' },
    wire: { ...wireCall, raw_arguments: '{"nestedKey":"preserved"}' },
    response: { hookSpecificOutput: { hookEventName: 'PreToolUse', permissionDecision: 'deny',
      permissionDecisionReason: 'preview disabled' } },
    output: { decision: 'deny', reason: 'preview disabled' },
  },
  PermissionRequest: {
    input: { ...call, reason: 'approval needed' }, wire: { ...wireCall, reason: 'approval needed' },
    response: specific('PermissionRequest', { decision: { behavior: 'allow', updatedInput: { safe: true } } }),
    output: { decision: 'allow', updatedArgs: { safe: true } },
  },
  PermissionDenied: {
    input: { ...call, reason: 'declined', by: 'approver' }, wire: { ...wireCall, reason: 'declined', by: 'approver' },
    response: specific('PermissionDenied', context), output: context,
  },
  PostToolUse: {
    input: { ...call, result: success, durationMs: 12.5 },
    wire: { ...wireCall, tool_response: success, duration_ms: 12.5 },
    response: { ...block, ...specific('PostToolUse', { ...context, updatedToolOutput: 'redacted' }) },
    output: { ...block, ...context, updatedResult: [{ type: 'text', text: 'redacted' }] },
  },
  PostToolUseFailure: {
    input: { ...call, result: failure, error, durationMs: 9 },
    wire: { ...wireCall, tool_response: failure, error, duration_ms: 9 },
    response: specific('PostToolUseFailure', context), output: context,
  },
  PostToolBatch: {
    input: { calls: [{ toolName: call.toolName, toolCallId: call.toolCallId, isError: false }] },
    wire: { tool_calls: [{ tool_name: 'preview', tool_use_id: 'call-1', is_error: false }] },
    response: { ...block, ...specific('PostToolBatch', context) }, output: { ...block, ...context },
  },
  Stop: {
    input: completion, wire: wireCompletion, response: block, output: block,
  },
  StopFailure: {
    input: { error, reason: failedReason }, wire: { error, reason: failedReason },
    response: { systemMessage: 'provider failed' }, output: { systemMessage: 'provider failed' },
  },
  PreCompact: {
    input: { trigger: 'manual' }, wire: { trigger: 'manual', custom_instructions: null },
    response: { ...block, ...specific('PreCompact', { customInstructions: 'keep decisions' }) },
    output: { ...block, customInstructions: 'keep decisions' },
  },
  PostCompact: {
    input: { trigger: 'pressure', summary: 'compacted' },
    wire: { trigger: 'pressure', summary: 'compacted', compact_summary: 'compacted' },
    response: specific('PostCompact', context), output: context,
  },
  SubagentStart: {
    input: { agentId: 'worker-1', agentType: 'reviewer', task: 'inspect' },
    wire: { agent_id: 'worker-1', agent_type: 'reviewer', task: 'inspect' },
    response: { ...block, ...specific('SubagentStart', context) }, output: { ...block, ...context },
  },
  SubagentStop: {
    input: { agentId: 'worker-1', agentType: 'reviewer', lastAssistantMessage: 'done', stopHookActive: false },
    wire: { agent_id: 'worker-1', agent_type: 'reviewer', last_assistant_message: 'done', stop_hook_active: false },
    response: block, output: block,
  },
  TaskCreated: {
    input: { taskId: 'task-1', subject: 'review', description: 'inspect', assignee: 'worker-1' },
    wire: { task_id: 'task-1', task_subject: 'review', task_description: 'inspect', assignee: 'worker-1' },
    response: block, output: block,
  },
  TaskCompleted: {
    input: { taskId: 'task-1', subject: 'review', assignee: 'worker-1' },
    wire: { task_id: 'task-1', task_subject: 'review', assignee: 'worker-1' },
    response: block, output: block,
  },
  InstructionsLoaded: {
    input: { source: '/skills/review/SKILL.md', loadReason: 'skill-activated', id: 'review' },
    wire: { source: '/skills/review/SKILL.md', load_reason: 'skill-activated', id: 'review' },
    response: { systemMessage: 'loaded' }, output: { systemMessage: 'loaded' },
  },
  PreModelSwitch: {
    input: binding, wire: wireBinding,
    response: specific('PreModelSwitch', { permissionDecision: 'deny', permissionDecisionReason: 'model policy' }),
    output: { decision: 'deny', reason: 'model policy' },
  },
  PostModelSwitch: {
    input: binding, wire: wireBinding, response: specific('PostModelSwitch', context), output: context,
  },
  Notification: {
    input: { notificationType: 'approval-pending', message: 'waiting' },
    wire: { notification_type: 'approval-pending', message: 'waiting' },
    response: { continue: false, stopReason: 'cancelled', systemMessage: 'approval wait' },
    output: { continue: false, stopReason: 'cancelled', systemMessage: 'approval wait' },
  },
} satisfies { [E in HookEventName]: Fixture<E> }

it.each(HOOK_EVENT_NAMES)('%s round-trips through a real command hook', async event => {
  const dir = mkdtempSync(join(tmpdir(), 'sdk wire '))
  const fixture = fixtures[event]
  try {
    writeFileSync(join(dir, 'hook.mjs'), `
      import { readFileSync, writeFileSync } from 'node:fs'
      const input = JSON.parse(readFileSync(0, 'utf8'))
      writeFileSync('received.json', JSON.stringify(input))
      console.log(JSON.stringify(${JSON.stringify(fixture.response)}))
    `)
    const hook = commandHook({ command: process.execPath, args: ['hook.mjs'], projectDir: dir })
    const identity = { conversationId: 'conversation-1', runId: 'run-1', turn: 2, step: 3 }
    await expect(hook({
      ...identity, ...fixture.input, hookEventName: event, signal: new AbortController().signal,
    })).resolves.toEqual(fixture.output)
    expect(JSON.parse(readFileSync(join(dir, 'received.json'), 'utf8'))).toEqual({
      hook_event_name: event, session_id: 'conversation-1', run_id: 'run-1',
      turn: 2, step: 3, cwd: dir, ...fixture.wire,
    })
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
