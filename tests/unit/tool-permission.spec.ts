import { describe, expect, it, vi } from 'vitest'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'
import { fixedApprovalBroker, type ApprovalDecision } from '../../packages/core/src/agent/tool/approval.ts'
import { dispatchToolCall } from '../../packages/core/src/agent/tool/pipeline.ts'
import { ToolRegistry } from '../../packages/core/src/agent/tool/registry.ts'

describe('tool approval verdicts', () => {
  it.each(['allow\0', { toString: () => 'allow' }])('rejects malformed broker replies', async answer => {
    const execute = vi.fn(() => 'ran')
    const catalog = new ToolRegistry()
    catalog.register({ name: 't', description: 'Test tool', parameters: { type: 'object' }, execute })
    await expect(dispatchToolCall({
      catalog,
      call: { callId: ToolCallId('call_1'), toolName: 't', rawArguments: '{}' },
      position: { turn: 1, step: 1 },
      signal: new AbortController().signal,
      interceptors: [{ name: 'policy', before: async () => ({ kind: 'ask' }) }],
      approvals: fixedApprovalBroker(answer as unknown as ApprovalDecision),
    })).rejects.toMatchObject({ code: 'INVALID_APPROVAL_DECISION', message: 'invalid approval decision' })
    expect(execute).not.toHaveBeenCalled()
  })
})
