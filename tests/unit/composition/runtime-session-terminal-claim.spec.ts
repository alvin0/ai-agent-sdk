import { expect, it, vi } from 'vitest'
import type { RunReport } from '../../../packages/core/src/agent/accounting/delivery-types.ts'
import { RunEventBuffer } from '../../../packages/core/src/agent/accounting/event-buffer.ts'
import type { RunLedger } from '../../../packages/core/src/agent/accounting/ledger.ts'
import { deferred } from '../../../packages/core/src/agent/define/session/common.ts'
import { sealRuntimeRun } from '../../../packages/core/src/agent/define/session/run-seal.ts'
import type { AgentResponse } from '../../../packages/core/src/agent/define/session/types.ts'
import type { AgentRunEvent } from '../../../packages/core/src/agent/mode/run-agent.ts'
import type { ToolSourceRunReference } from '../../../packages/core/src/agent/tool/source-types.ts'
import { createRuntimeLeaseState } from '../../../packages/core/src/internal/rust-runtime/lease-state.ts'

it('retains one canonical observer error and cleanup when sealing is repeated', async () => {
  const observerError = new Error('terminal observer rejected')
  const finalize = vi.fn(async () => { throw observerError })
  const buffer = new RunEventBuffer<AgentRunEvent>()
  const report = deferred<RunReport>()
  const result = deferred<AgentResponse>()
  const toolSources = deferred<readonly ToolSourceRunReference[]>()
  const inputs = {
    ledger: { finalize } as unknown as RunLedger,
    buffer, report, result, toolSources,
    currentToolSources: () => [],
    terminal: createRuntimeLeaseState(),
    abort: vi.fn(),
    release: vi.fn(),
  }
  const seen = Promise.allSettled([report.promise, result.promise, buffer.take()])
  const first = sealRuntimeRun(inputs)
  expect(sealRuntimeRun(inputs)).toBe(first)
  expect(finalize).toHaveBeenCalledTimes(1)
  expect(inputs.abort).toHaveBeenCalledTimes(1)
  const rejected = await seen
  for (const artifact of rejected) {
    expect(artifact.status).toBe('rejected')
    if (artifact.status === 'rejected') expect(artifact.reason).toBe(observerError)
  }
  expect(inputs.release).toHaveBeenCalledTimes(1)
})
