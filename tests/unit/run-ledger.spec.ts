import { describe, expect, it } from 'vitest'
import {
  createSpanId,
  createTraceId,
  disabledDeliverySummary,
  NOOP_OBSERVATION_PORT,
  OBSERVATION_ERROR_CODES,
  type ModelCallReport,
  type ObservationEvent,
} from '../../packages/core/src/observation/index.ts'
import { RunLedger } from '../../packages/core/src/agent/accounting/ledger.ts'

function call(overrides: Partial<ModelCallReport> = {}): ModelCallReport {
  return {
    runId: 'run',
    traceId: createTraceId(),
    modelCallId: 'call-1',
    spanId: createSpanId(),
    provider: 'fixture',
    model: 'model',
    status: 'success',
    startedAt: '2026-09-01T00:00:00.000Z',
    endedAt: '2026-09-01T00:00:01.000Z',
    durationMs: 1_000,
    finishReason: 'stop',
    coverage: 'complete',
    reported: { inputTokens: 2, outputTokens: 3, reasoningTokens: 2, totalTokens: 5 },
    attempts: [],
    possiblyBilledAttemptsWithoutUsage: 0,
    authoritative: true,
    delivery: disabledDeliverySummary(),
    ...overrides,
  }
}

function ledger(overrides: Partial<ConstructorParameters<typeof RunLedger>[0]> = {}) {
  return new RunLedger({ agentId: 'agent', mode: 'basic', maxTurns: 4, defectMode: 'test', ...overrides })
}

const request = { provider: 'fixture', model: 'model', messages: [] } as const

it.each(['reliable', 'audit'] as const)(
  'preserves the highest run boundary and separately checks terminal durability in %s mode', async mode => {
    const events: ObservationEvent[] = []
    const state = ledger({
      observation: {
        ...NOOP_OBSERVATION_PORT, mode,
        capture(event) {
          events.push(event)
          return { eventId: event.eventId, status: 'accepted', durable: true, boundary: 'remote-acknowledged' }
        },
        checkpoint(event) {
          events.push(event)
          return Promise.resolve({ eventId: event.eventId, status: 'accepted', durable: false, boundary: 'none' })
        },
      },
    })
    const report = await state.finalize('success', true)
    expect(events.map(event => event.phase)).toEqual(['start', 'end'])
    expect(events[1]!.sequence).toBeGreaterThan(events[0]!.sequence)
    expect(Date.parse(events[1]!.occurredAt)).toBeGreaterThanOrEqual(Date.parse(events[0]!.occurredAt))
    expect(report.delivery).toMatchObject({
      requiredBoundary: 'remote-acknowledged', reachedBoundary: 'remote-acknowledged',
      complete: true, acceptedCritical: 2, rejectedCritical: 0, pendingCritical: 0,
      lastFailure: { code: OBSERVATION_ERROR_CODES.CAPTURE_REJECTED },
    })
    expect(state.terminalAuditFailure).toBe(mode === 'audit')
  },
)

describe('canonical agent run ledger', () => {
  it('latches the mandatory stop returned for duplicate reports in production mode', async () => {
    const state = ledger({ defectMode: 'production' })
    const report = call()
    await state.recordModelCall(report, request)
    const decision = await state.recordModelCall(report, request)
    expect(decision.usageRequired).toBe(true)
    expect(state.usageStop).toBe(decision)
    expect((await state.finalize('success', false)).modelCalls).toHaveLength(1)
  })
  it.each(['fail', 'warn'] as const)(
    'retains the first %s usage stop after a later successful report', async onMissing => {
    const state = ledger({ cumulativeTokenBudget: true, usagePolicy: { onMissing } })
    const decision = await state.recordModelCall(call({ coverage: 'missing', reported: {}, authoritative: false,
      possiblyBilledAttemptsWithoutUsage: 1 }), request)
    await state.recordModelCall(call({ modelCallId: 'later' }), request)
    expect(state.usageStop).toBe(decision)
    const final = await state.finalize('success', false)
    expect(final.modelCalls).toHaveLength(2)
    expect(state.usageStop).toBe(decision)
  })
  it.each(['fail', 'warn'] as const)('latches %s usage stop before immediate finalization', async onMissing => {
    const state = ledger({ cumulativeTokenBudget: true, usagePolicy: { onMissing } })
    const recording = state.recordModelCall(call({
      coverage: 'missing', reported: {}, authoritative: false, possiblyBilledAttemptsWithoutUsage: 1,
    }), request)
    expect(state.usageStop).toMatchObject(onMissing === 'fail'
      ? { usageRequired: true } : { usageUnavailable: true })
    const finalizing = state.finalize('success', false)
    expect(state.usageStop).toBe(await recording)
    expect((await finalizing).errors).toContainEqual(expect.objectContaining({
      code: onMissing === 'fail' ? 'USAGE_REQUIRED' : 'USAGE_MISSING',
    }))
  })

  it('charges estimation projection overhead while preserving raw evidence at the ledger limit', async () => {
    const raw = call({ coverage: 'partial', reported: { inputTokens: 7 }, authoritative: false })
    const estimated = { outputTokens: 3, totalTokens: 10 }
    const state = ledger({
      limits: { maxSerializedBytes: new TextEncoder().encode(JSON.stringify(raw)).byteLength
        + new TextEncoder().encode(JSON.stringify(estimated)).byteLength },
      usagePolicy: { onMissing: 'estimate', estimator: { id: 'bounded', estimate: () => estimated } },
    })
    await expect(state.recordModelCall(raw, request)).rejects.toMatchObject({ code: 'LEDGER_LIMIT_EXCEEDED' })
    const final = await state.finalize('error', false)
    expect(final.modelCalls[0]?.reported).toEqual({ inputTokens: 7 })
    expect(final.modelCalls[0]?.estimated).toBeUndefined()
  })

  it.each(['resolve', 'reject'] as const)('seal retains raw evidence and ignores late estimator %s', async action => {
    let resolve!: (value: { totalTokens: number }) => void
    let reject!: (error: Error) => void
    const pending = new Promise<{ totalTokens: number }>((done, fail) => { resolve = done; reject = fail })
    let entered!: () => void
    const ready = new Promise<void>(done => { entered = done })
    const state = ledger({ usagePolicy: { onMissing: 'estimate', estimator: {
      id: 'late', estimate: () => { entered(); return pending },
    } } })
    const raw = call({ coverage: 'partial', reported: { inputTokens: 7 }, authoritative: false })
    const recording = state.recordModelCall(raw, request)
    await ready
    const sealed = await state.finalize('aborted', false)
    expect(sealed.modelCalls[0]?.reported).toEqual({ inputTokens: 7 })
    expect(sealed.usage.authoritative).toBe(false)
    expect(await recording).toMatchObject({ usageRequired: true })
    const snapshot = JSON.stringify(sealed)
    if (action === 'resolve') resolve({ totalTokens: 99 })
    else reject(new Error('late failure must be observed'))
    await new Promise(done => setTimeout(done, 0))
    expect(JSON.stringify(await state.finalize('success', true))).toBe(snapshot)
  })

  it.each([
    () => { throw new Error('sync') },
    () => Promise.reject(new Error('async')),
    () => ({ totalTokens: -1 }),
    () => ({}),
  ])('retains raw usage on invalid estimation %#', async estimate => {
    const state = ledger({ usagePolicy: { onMissing: 'estimate', estimator: { id: 'bad', estimate } } })
    const decision = await state.recordModelCall(call({
      coverage: 'partial', reported: { inputTokens: 7 }, authoritative: false,
    }), request)
    expect(decision.usageRequired).toBe(true)
    const final = await state.finalize('error', false)
    expect(final.modelCalls[0]?.reported).toEqual({ inputTokens: 7 })
    expect(final.modelCalls[0]?.estimated).toBeUndefined()
    expect(final.errors).toContainEqual(expect.objectContaining({ code: 'USAGE_REQUIRED' }))
  })

  it.each([0, -1, Infinity, NaN, 0.5, 2_147_483_648])('rejects invalid estimation deadline %s', estimateTimeoutMs => {
    expect(() => ledger({ usagePolicy: { estimateTimeoutMs } })).toThrow()
  })

  it('aggregates complete usage without double-counting reasoning tokens', async () => {
    const state = ledger()
    await state.recordModelCall(call(), request)
    const report = await state.finalize('success', true)

    expect(report.usage).toMatchObject({
      reported: { inputTokens: 2, outputTokens: 3, reasoningTokens: 2, totalTokens: 5 },
      authoritative: true,
      coverage: { logicalCalls: 1, complete: 1, missing: 0 },
    })
    expect(report.operationCounts['model-call']).toMatchObject({ total: 1, success: 1 })
    expect(report.modelCalls[0]?.delivery).toBe(report.delivery)
    expect(Object.isFrozen(report)).toBe(true)
  })

  it('uses explicit zero only for an authoritative run with no model calls', async () => {
    const report = await ledger().finalize('success', true)
    expect(report.usage).toEqual({
      reported: { inputTokens: 0, outputTokens: 0, totalTokens: 0 },
      coverage: {
        logicalCalls: 0, attempts: 0, complete: 0, partial: 0, estimated: 0,
        missing: 0, notApplicable: 0, possiblyBilledAttemptsWithoutUsage: 0,
      },
      authoritative: true,
    })
  })

  it('keeps missing usage empty and applies warn budget protection', async () => {
    const state = ledger({ cumulativeTokenBudget: true })
    const decision = await state.recordModelCall(call({
      coverage: 'missing', reported: {}, authoritative: false,
      possiblyBilledAttemptsWithoutUsage: 1,
    }), request)
    expect(decision).toMatchObject({ usageRequired: false, usageUnavailable: true })
    const report = await state.finalize('success', false)
    expect(report.usage.reported).toEqual({})
    expect(report.usage.authoritative).toBe(false)
    expect(report.errors).toContainEqual(expect.objectContaining({ code: 'USAGE_MISSING' }))
  })

  it('stores estimates separately and fills only counters absent from reported usage', async () => {
    const state = ledger({
      usagePolicy: {
        onMissing: 'estimate',
        estimator: {
          id: 'fixture-estimator',
          estimate: () => ({ inputTokens: 7, outputTokens: 3, totalTokens: 10 }),
        },
      },
    })
    const decision = await state.recordModelCall(call({
      coverage: 'partial', reported: { outputTokens: 3 }, authoritative: false,
      possiblyBilledAttemptsWithoutUsage: 1,
    }), request)
    expect(decision.report.estimated).toEqual({ inputTokens: 7, totalTokens: 10 })
    expect(decision.report.coverage).toBe('partial')
    const report = await state.finalize('success', true)
    expect(report.usage.reported).toEqual({ outputTokens: 3 })
    expect(report.usage.estimated).toEqual({ inputTokens: 7, totalTokens: 10 })
    expect(report.usage.authoritative).toBe(false)
  })

  it('turns fail policy and estimator failure into USAGE_REQUIRED decisions', async () => {
    for (const usagePolicy of [
      { onMissing: 'fail' as const },
      { onMissing: 'estimate' as const, estimator: { id: 'broken', estimate: () => { throw new Error('broken') } } },
    ]) {
      const state = ledger({ usagePolicy })
      const decision = await state.recordModelCall(call({
        coverage: 'missing', reported: {}, authoritative: false,
        possiblyBilledAttemptsWithoutUsage: 1,
      }), request)
      expect(decision.usageRequired).toBe(true)
      const report = await state.finalize('error', false)
      expect(report.errors).toContainEqual(expect.objectContaining({ code: 'USAGE_REQUIRED' }))
    }
  })

  it('rejects duplicate/orphan terminals in test mode and closes leaks as unknown in production', async () => {
    const strict = ledger()
    const id = strict.startOperation('tool', { operationId: 'tool-1' })
    expect(() => strict.startOperation('tool', { operationId: id })).toThrow(/duplicate/)
    strict.endOperation(id, 'success')
    expect(() => strict.endOperation(id, 'success')).toThrow(/duplicate/)
    expect(() => strict.endOperation('absent', 'success')).toThrow(/orphan/)

    const production = new RunLedger({ agentId: 'agent', mode: 'basic', maxTurns: 1 })
    production.startOperation('hook', { operationId: 'open-hook' })
    const report = await production.finalize('success', true)
    expect(report.status).toBe('unknown')
    expect(report.operationCounts.hook).toMatchObject({ total: 1, unknown: 1 })
    expect(report.errors).toContainEqual(expect.objectContaining({ code: 'OPERATION_TERMINAL_MISSING' }))
  })

  it('records tool error results by type and message, not [object Object]', async () => {
    const state = ledger()
    const id = state.startOperation('tool', { operationId: 'tool-error' })
    state.endOperation(id, 'error', { error: { type: 'ToolError', message: 'invalid spawn batch', code: 'INVALID' } })
    const report = await state.finalize('success', true)
    expect(report.errors).toContainEqual({ type: 'ToolError', message: 'invalid spawn batch', code: 'INVALID' })
  })

  it('fails closed when ledger model, attempt, tool, or byte limits are exceeded', async () => {
    const modelBound = ledger({ limits: { maxModelCalls: 1 } })
    await modelBound.recordModelCall(call(), request)
    await expect(modelBound.recordModelCall(call({ modelCallId: 'call-2' }), request))
      .rejects.toMatchObject({ code: 'LEDGER_LIMIT_EXCEEDED' })

    const attemptBound = ledger({ limits: { maxAttemptsPerCall: 1 } })
    await expect(attemptBound.recordModelCall(call({
      attempts: [
        {
          attemptId: 'one', spanId: createSpanId(), attemptNumber: 1, status: 'success',
          startedAt: '', endedAt: '', durationMs: 0, dispatchState: 'sent', coverage: 'complete', reported: {},
        },
        {
          attemptId: 'two', spanId: createSpanId(), attemptNumber: 2, status: 'success',
          startedAt: '', endedAt: '', durationMs: 0, dispatchState: 'sent', coverage: 'complete', reported: {},
        },
      ],
    }), request)).rejects.toMatchObject({ code: 'LEDGER_LIMIT_EXCEEDED' })

    const toolBound = ledger({ limits: { maxToolCalls: 1 } })
    toolBound.startOperation('tool')
    expect(() => toolBound.startOperation('tool')).toThrow(expect.objectContaining({ code: 'LEDGER_LIMIT_EXCEEDED' }))

    const byteBound = ledger({ limits: { maxSerializedBytes: 32 } })
    expect(() => byteBound.startOperation('memory', { data: { operation: 'x'.repeat(64) } }))
      .toThrow(expect.objectContaining({ code: 'LEDGER_LIMIT_EXCEEDED' }))
  })
})
