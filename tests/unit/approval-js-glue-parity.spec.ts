import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import {
  createApprovalBroker, createApprovalRequest, withApprovalPersistence, type ApprovalRequest,
} from '../../packages/core/src/agent/tool/approval.ts'
import { ToolCallId } from '../../packages/core/src/primitives/index.ts'

const fixture = new URL('../fixtures/parity/tool/approval-glue.json', import.meta.url)

it('replays registration, capacity, scoped abort, and persistence ordering', async () => {
  const order: string[] = []
  const broker = createApprovalBroker({ maxPending: 1 })
  const request = (name: string, runId: string) => createApprovalRequest({
    callId: ToolCallId(name), toolName: 'inspect', args: { name }, turn: 1, step: 1, runId,
  })
  const dispose = broker.onRequest(value => {
    order.push('publish:' + value.callId + ':' + broker.pending().map(item => item.callId).join(','))
    if (value.callId === 'saved') broker.resolve(value.approvalRequestId, 'allow')
  })
  const saved = withApprovalPersistence(broker, {
    async savePending(value) { order.push('save:' + value.callId) },
    async saveDecision(value, decision) { order.push('decision:' + value.callId + ':' + decision) },
  })
  const savedOutcome = await saved.request(request('saved', 'run-1'))
  const existing = request('existing', 'run-1')
  const pending = broker.request(existing)
  const overflow = await broker.request(request('overflow', 'run-2')).catch(message)
  const stale = await broker.request(existing).catch(message)
  broker.abortRun('run-2')
  const afterOtherRun = broker.pending().map(item => item.callId)
  broker.abortRun('run-1')
  const aborted = await pending
  dispose()
  const caller = new AbortController()
  const cancelled = broker.request(request('cancelled', 'run-1'), caller.signal)
  caller.abort()
  const actual = { order, savedOutcome, overflow, stale, afterOtherRun, aborted, cancelled: await cancelled,
    pending: broker.pending().map((item: ApprovalRequest) => item.callId) }
  expect(actual).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

function message(error: unknown): string {
  if (error instanceof Error) return error.message
  throw error
}

it('keeps a journal callback rejection by identity and unlinks the parked request', async () => {
  const broker = createApprovalBroker()
  const cause = Object.freeze({ reason: 'journal offline' })
  const persisted = withApprovalPersistence(broker, {
    async savePending() { throw cause },
    async saveDecision() { throw new Error('Unexpected decision write') },
  })
  const request = createApprovalRequest({
    callId: ToolCallId('failed-write'), toolName: 'inspect', args: {}, turn: 1, step: 1,
  })
  await expect(persisted.request(request)).rejects.toBe(cause)
  expect(broker.pending()).toEqual([])
})
