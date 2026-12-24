import assert from 'node:assert/strict'
import test from 'node:test'
import { registerRuntimePolicyContracts } from './runtime-policy-contracts.mjs'

function using(State, args, exercise) {
  const state = new State(...args)
  try {
    exercise(state)
  } finally {
    state.free?.()
  }
}

function checkCatalog({ CatalogCache }) {
  using(CatalogCache, [10, 20, 5, 40], cache => {
    assert.equal(cache.reuse(100, false), 0)
    assert.equal(cache.beginSuccess(100), 110)
    assert.equal(cache.nextRevision(), 1)
    cache.commitSuccess(false, 110)
    assert.equal(cache.reuse(105, false), 1)
    assert.equal(cache.reuse(110, false), 0)
    assert.equal(cache.beginFailure(110), 115)
    assert.equal(cache.canServeStale(130), true)
    assert.equal(cache.canServeStale(131), false)
    assert.equal(cache.reuse(111, false), 2)
    assert.equal(cache.reuse(111, true), 0)
    assert.equal(cache.beginFailure(115), 125)
    assert.equal(cache.nextRevision(), 2)
    cache.commitSuccess(true, 0)
    assert.equal(cache.reuse(500, true), 1)
  })
}

function checkFinalization(binding) {
  assert.equal(binding.finalizeWindowReason(1, false, 3, 3), true)
  assert.equal(binding.finalizeWindowReason(2, true, 0, 3), true)
  assert.equal(binding.finalizeWindowReason(2, false, 3, 3), false)
  assert.equal(binding.finalizeWindowFits(10, 3, 12), false)
  assert.equal(binding.finalizeWindowFits(10, 3, 13), true)
  assert.equal(binding.finalizedAnswerAction(0), 0)
  assert.equal(binding.finalizedAnswerAction(3), 1)
  assert.equal(binding.finalizedAnswerAction(7), 0)
  assert.equal(binding.finalizedAnswerAction(15), 2)
  assert.equal(binding.terminalAnswerAction(0, 9, 0, 0), 1)
  assert.equal(binding.terminalAnswerAction(1, 7, 0, 2), 3)
  assert.equal(binding.terminalAnswerAction(1, 31, 0, 2), 2)
  assert.equal(binding.terminalAnswerAction(1, 23, 0, 2), 0)
  assert.equal(binding.terminalAnswerAction(2, 3, 0, 0), 4)
  assert.equal(binding.terminalAnswerAction(2, 1, 0, 0), 5)
  assert.equal(binding.terminalAnswerAction(3, 0, 3, 3), 6)
  assert.equal(binding.terminalAnswerAction(3, 0, 2, 3), 7)
  assert.throws(() => binding.finalizedAnswerAction(3.5))
  assert.throws(() => binding.terminalAnswerAction(100, 0, 0, 0))
}

function checkDeepMode(binding) {
  const reads = []
  const facts = new Map([[2, 1], [3, 1], [10, 2], [11, 1]])
  const decision = binding.deepModeDecision(fact => {
    reads.push(fact)
    return facts.get(fact) ?? 0
  }, 3)
  assert.equal(decision, 3)
  assert.deepEqual(reads, [0, 1, 2, 3, 4, 2, 3, 4, 9, 10, 11, 8])
  assert.equal(binding.agentModeCompletionGate(true, fact => Number(fact === 13)), true)
  assert.equal(binding.agentModeSubmissionGate(fact => Number(fact === 17 || fact === 18)), true)
  assert.equal(binding.agentModeProgressGate(false, fact => Number(fact === 19 || fact === 4)), 2)
  const thrown = new TypeError('fact reader stopped')
  assert.throws(() => binding.deepModeDecision(() => { throw thrown }, 3), error => error === thrown)
  let coercions = 0
  const object = { toString: () => { coercions++; return 'callback failure' } }
  for (const value of [7, undefined, object]) {
    assert.throws(() => binding.agentModeSubmissionGate(() => { throw value }), error => error === value)
  }
  assert.equal(coercions, 0)
}

function checkAnswerDirectives(binding) {
  assert.equal(binding.agentAnswerHold(true, false), true)
  assert.equal(binding.agentAnswerHold(false, true), true)
  assert.equal(binding.agentAnswerHold(false, false), false)
  const interruptedMarker = new Set([3, 6, 7])
  assert.equal(binding.agentAnswerDirective(1, fact => Number(interruptedMarker.has(fact))), 3)
  const reads = []
  const embeddedMarker = binding.agentAnswerDirective(0, fact => {
    reads.push(fact)
    return Number(fact === 0 || fact === 5)
  })
  assert.equal(embeddedMarker, 5)
  assert.deepEqual(reads, [0, 1, 2, 4, 5])
  assert.throws(() => binding.agentAnswerDirective(9, () => 0), /invalid agent answer phase/)
  checkAnswerMarker(binding)
}

function checkAnswerMarker(binding) {
  const marker = '<<deep-mode:answer-unchanged>>'
  const inputs = ['', '\u0085', '\u180e', '\ufeff\u00a0', '\ud800\udc00\ud800', `${marker}\u0085`,
    `\ufeff${marker} \ud800`, `before${marker}${marker}\u00a0after`, `\ud800<${marker}<`,
    ...Array.from({ length: marker.length + 1 }, (_, index) => `\u200a${marker.slice(0, index)}\ufeff`)]
  for (const text of inputs) {
    const units = Uint16Array.from({ length: text.length }, (_, index) => text.charCodeAt(index))
    const trimmed = text.trim()
    const prefix = marker.startsWith(trimmed)
    const checks = [prefix, trimmed === marker, text.includes(marker),
      prefix || text.trimStart().startsWith(marker), trimmed.length > 0 && prefix, trimmed === '']
    for (const [test, expected] of checks.entries()) {
      assert.equal(binding.agentMarkerCheck(units, test), expected)
      if (binding.agentMarkerCheckText) assert.equal(binding.agentMarkerCheckText(text, test), expected)
    }
    const stripped = text.replaceAll(marker, '')
    let tail = Math.min(stripped.length, marker.length - 1)
    while (tail > 0 && !marker.startsWith(stripped.slice(-tail))) tail--
    for (const [mode, expected] of [stripped, stripped.trim(), stripped].entries()) {
      const held = mode === 2 ? tail : 0
      const result = held > 0 || expected !== text
        ? [held, ...Array.from({ length: expected.length }, (_, index) => expected.charCodeAt(index))] : []
      assert.deepEqual([...binding.agentMarkerProject(units, mode)], result)
      if (binding.agentMarkerProjectText) assert.deepEqual([...binding.agentMarkerProjectText(text, mode)], result)
    }
  }
}

function checkHistory({ HistoryIndex }) {
  using(HistoryIndex, [], history => {
    const id = Uint16Array.of(0xd800)
    assert.equal(history.compactionGuard(id, 2), 1)
    history.recordCompaction(id, 1)
    assert.equal(history.compactionGuard(id, 1), 2)
    assert.equal(history.compactionGuard(Uint16Array.of(0xfffd), 2), 1)
    assert.equal(history.compactionOutcome(id, 1), 1)
    history.recordCompaction(id, 2)
    assert.equal(history.compactionOutcome(id, 1), 0)
    assert.equal(history.compactionStep(0, 2, 0), 1)
    assert.equal(history.compactionStep(0, 4, 0), 0)
    assert.equal(history.compactionStep(0, 6, 1), 1)
    assert.equal(history.compactionStep(0, 5, 0), 0)
    assert.equal(history.compactionStep(0, 6, 1), 0)
    assert.equal(history.compactionStep(0, 3, 0), 5)
    history.recordMessageTriple(2, 9, 0)
    assert.equal(history.hasVisibleInRange(0, 0), false)
    const fork = history.fork()
    try {
      fork.removeRange(1, 8)
      assert.equal(fork.hasVisibleInRange(1, 8), false)
      assert.equal(history.hasVisibleInRange(1, 8), true)
      assert.equal(fork.firstInvisible(Uint32Array.of(0, 9, 2), true), 2)
      fork.removeTargets(Uint32Array.of(9))
      assert.equal(fork.hasVisibleInRange(9, 9), false)
    } finally {
      fork.free?.()
    }
  })
}

function checkSkills({ SkillCatalogAdmission }) {
  using(SkillCatalogAdmission, [1, 12, true], skills => {
    assert.equal(skills.strict, true)
    assert.equal(skills.preflight(3, false, true), 1)
    assert.equal(skills.preflight(3, true, true), 0)
    assert.equal(skills.commit(3, 12, true), 0)
    assert.equal(skills.preflight(3, true, true), 2)
    assert.equal(skills.preflight(4, true, true), 3)
    assert.equal(skills.commit(3, 1, false), 4)
    assert.equal(skills.commit(3, 0, false), 3)
  })
}

function checkToolPairing({ planHistoryToolPairing }) {
  const metadata = Uint32Array.of(
    0, 2, 1, 1, 1, 1, 0,
    4, 1, 0, 2, 0, 1, 0, 0, 2, 2,
    8, 2, 1, 1, 1, 1, 0,
  )
  assert.deepEqual(planHistoryToolPairing(metadata), Uint32Array.of(0, 0xffff_ffff, 4, 2))
}

function checkTeamSynthesis({ TeamSynthesisGuard }) {
  using(TeamSynthesisGuard, [4, 1], guard => {
    assert.equal(guard.used, 0)
    assert.equal(guard.exhausted, false)
    guard.wake()
    assert.equal(guard.used, 1)
    assert.equal(guard.exhausted, true)
    guard.observe(4, 0)
    assert.equal(guard.exhausted, true)
    guard.observe(5, 0)
    assert.equal(guard.exhausted, false)
    guard.wake()
    guard.observe(5, 1)
    assert.equal(guard.used, 0)
  })
}

function checkContextSection(binding) {
  const reads = []
  const action = binding.contextSectionDecision(fact => {
    reads.push(fact)
    return Number(fact === 1)
  }, 100)
  assert.equal(action, 1)
  assert.deepEqual(reads, [0, 1])
  assert.equal(binding.contextSectionNeedsResync(true, true), false)
  assert.equal(binding.contextSectionNeedsResync(false, true), true)
  assert.equal(binding.contextSectionNeedsResync(true, false), true)
}

function checkDelivery(binding) {
  using(binding.DeliveryQueueBudget, [2, 8, 2, 7], budget => {
    budget.add(5)
    budget.add(3)
    budget.protect(5)
    assert.equal(budget.hasBatchBacklog(), false)
    assert.equal(budget.admission(1, true, true), 2)
    budget.remove(3, false)
    assert.equal(budget.hasNoBacklog(), true)
    assert.equal(budget.queuedBytes, 5)
    budget.unprotect(5)
    assert.equal(budget.underPressure(0.5), true)
    budget.recordRetained(9)
    assert.equal(budget.queuedBytes, 14)
    assert.equal(budget.admission(1, false, false), 1)
    assert.throws(() => budget.recordRetained(-1))
    assert.equal(budget.queuedBytes, 14)
  })
  assert.equal(binding.deliveryBatchPrefix(Float64Array.of(5, -2, 1, -3), 10, 19), 3)
  assert.equal(binding.deliveryBatchPrefix(Float64Array.of(5), 10, 14), -1)
  assert.equal(binding.deliveryRetryDelay(3, 250, 30_000), 1000)
}

function checkDeliveryScheduler(binding) {
  const policies = binding.deliverySchedulerPolicies()
  assert(policies instanceof Uint8Array)
  const { exporter, retry, settlement } = JSON.parse(new TextDecoder().decode(policies))
  assert.equal(exporter.length, 16)
  assert.equal(exporter[15], 3)
  assert.equal(exporter[13], 0)
  assert.equal(retry.length, 4)
  assert.equal(retry[1], 2)
  assert.equal(retry[3], 1)
  assert(Object.values(settlement).every(row => row.length === 8))
  assert.equal(settlement.failed[1], 14)
  assert.equal(settlement.failed[3], 22)
  assert.equal(settlement.failed[7], 2)
  assert.equal(settlement.deferred[3], 32)
}

function checkEmbeddingLimiter({ EmbeddingLimiter }) {
  using(EmbeddingLimiter, [], limiter => {
    assert.equal(limiter.step(0, false), true)
    assert.equal(limiter.dispatch(false), 0)
    assert.equal(limiter.step(6, false), true)
    assert.equal(limiter.step(3, true), false)
    assert.equal(limiter.step(6, false), false)
    assert.equal(limiter.step(0, false), false)
    assert.equal(limiter.finish(), 2)
    assert.equal(limiter.started, 1)
  })
  using(EmbeddingLimiter, [], limiter => {
    assert.equal(limiter.dispatch(false), 0)
    assert.equal(limiter.dispatch(true), -1)
    assert.equal(limiter.started, 1)
    assert.equal(limiter.finish(), 1)
  })
  using(EmbeddingLimiter, [], limiter => {
    assert.equal(limiter.step(4, true), false)
    assert.equal(limiter.finish(), 0)
  })
}

function checkEvidenceSelection(binding) {
  const classifications = Uint8Array.of(0, 1, 0, 0, 0, 0, 2, 0, 0)
  assert.deepEqual(binding.evidenceDiagnosticLines(classifications), Uint32Array.of(1, 2, 3, 4, 7, 8, 9))
  assert.deepEqual(binding.evidenceDiagnosticLines(Uint8Array.of(0, 0, 3, 0)), Uint32Array.of(2, 3, 4))
  using(binding.EvidenceSelection, [5], evidence => {
    for (const malformed of [0, -0, 1.5, NaN, Infinity, 6]) {
      assert.equal(evidence.acceptLine(malformed), false)
    }
    assert.equal(evidence.acceptLine(2), true)
    assert.equal(evidence.acceptLine(2), false)
    assert.equal(evidence.acceptLine(1), false)
    assert.equal(evidence.acceptLine(5), true)
    assert.deepEqual(evidence.selected(), Uint32Array.of(2, 5))
    assert.equal(evidence.covers(new Uint32Array()), false)
    assert.equal(evidence.covers(Uint32Array.of(5, 2, 2)), true)
    assert.equal(evidence.covers(Uint32Array.of(2, 3)), false)
  })
}

function checkLedger(binding) {
  assert.equal(binding.runModelUsagePlan('fail', false, true), 0)
  assert.equal(binding.runModelUsagePlan('estimate', true, false), 1)
  assert.equal(binding.runModelUsagePlan('fail', true, false), 2)
  assert.equal(binding.runModelUsagePlan('warn', true, false), 3)
  assert.equal(binding.runModelUsagePlan('warn', true, true), 4)
  assert.equal(binding.runDeliveryPlan(2, false, 0, 0), 6)
  assert.equal(binding.runDeliveryPlan(1, false, 0, 1), 1)
  assert.equal(binding.runDeliveryPlan(1, false, 1, 0), 1)
  assert.equal(binding.runDeliveryPlan(0, false, 0, 0), 1)
  assert.equal(binding.runDeliveryPlan(0, true, -0, 0), 4)
  assert.equal(binding.runTerminalDelivery(true, false, false), 1)
  assert.equal(binding.runTerminalDelivery(true, false, true), 2)
  assert.equal(binding.runTerminalDelivery(true, true, true), 0)
}

function checkOutputSchema(binding) {
  assert.equal(binding.outputSchemaSupportedFacts(Float64Array.of(0, 2, 0, 2, 1, 3)), true)
  assert.equal(binding.outputSchemaSupportedFacts(Float64Array.of(0, 2, 0, 4, 2, 1)), false)
  using(binding.OutputSchemaValidator, [], schema => {
    const limit = schema.visitLimit()
    assert.equal(limit, 100_000)
    assert.equal(schema.verdict(), 0)
    schema.observe(Float64Array.of(0, NaN, 5, 1, -0, 0), 2)
    assert.equal(schema.verdict(), 0)
    schema.observe(Float64Array.of(2, 0, 0), limit - 2)
    assert.equal(schema.verdict(), 1)
    schema.observe(new Float64Array(), 1)
    assert.equal(schema.verdict(), 2)
  })
}

function checkAssembly({ BlockCloseLedger }) {
  using(BlockCloseLedger, [], ledger => {
    const closed = ledger.commit(-1, true)
    const another = ledger.commit(-1, false)
    assert.equal(closed, ~0)
    assert.equal(another, 1)
    assert.throws(() => ledger.commit(99, true), /invalid block assembly slot/)
    assert.equal(ledger.commit(~closed, false), 0)
    assert.equal(ledger.commit(~closed, true), closed)
    assert.equal(ledger.commit(another, false), another)
  })
}

function checkImageRetention(binding) {
  assert.equal(binding.imageRetentionWindow(6, 2, true), 4)
  assert.equal(binding.imageRetentionWindow(2, 6, false), 2)
  const metrics = binding.summarizeImageRetention(Float64Array.of(50, 50, -4), 1, 2)
  assert.deepEqual(metrics, Float64Array.of(2, 100, 96))
}

function checkCompactionBudget(binding) {
  const operands = Float64Array.of(1000, 300, 0, 0.8, 0, 0.2, 0)
  assert.deepEqual(binding.resolveCompactionBudget(1, operands), Float64Array.of(700, 140))
  assert.deepEqual(binding.resolveCompactionBudget(0, operands), new Float64Array())
  assert.throws(() => binding.resolveCompactionBudget(8, operands))
  assert.throws(() => binding.resolveCompactionBudget(1, new Float64Array()))
  assert.equal(binding.worthCompacting(100, 199, 2, 1), true)
  assert.equal(binding.worthCompacting(100, 200, 2, 1), false)
  assert.equal(binding.worthCompacting(0, 0, 2, 1), false)
}

function checkContextEstimate({ estimateContextCost }) {
  const measure = Float64Array.of(0, 1, 0, 3, 4, 2)
  assert.deepEqual(estimateContextCost(measure), Float64Array.of(15, 7))
  assert.throws(() => estimateContextCost(new Float64Array()))
}

function checkCompactionState({ CompactionState }) {
  using(CompactionState, [], state => {
    assert.equal(state.isOverflowTurn(1), false)
    state.resetOverflowTurn(1)
    state.beginPressure()
    assert.equal(state.allowOverflow(1), true)
    assert.equal(state.isOverflowTurn(2), false)
    state.resetOverflowTurn(2)
    assert.equal(state.allowOverflow(1), true)
    state.completeOverflow()
    assert.equal(state.allowOverflow(1), false)
    state.beginPressure()
    assert.equal(state.allowOverflow(1), false)
    state.beginPressure()
    assert.equal(state.allowOverflow(1), true)
    state.setPressureBackoff(1)
    state.finishPressure(10, 10)
    const consume = () => state.consumePressureCooldown()
    assert.deepEqual(Array.from({ length: 5 }, consume), [true, true, true, true, false])
    state.failPressure()
    assert.deepEqual(Array.from({ length: 3 }, consume), [true, true, false])
  })
}

function checkBudgetReminders(binding) {
  const reminders = new Float64Array([6, 4, 1, 0, 4, 2, 2])
  assert.equal(binding.toolReminderCursor(reminders, true), 3)
  reminders.set([6, 13, 3, 1])
  assert.equal(binding.toolReminderCursor(reminders, false), -2)
  assert.equal(binding.toolReminderCursor(reminders, true), 0)
  assert.throws(() => binding.toolReminderCursor(new Float64Array(3), false), /invalid tool reminder/)
  assert.equal(binding.tokenReminderCursor(100, 76, 0), 2)
  assert.equal(binding.tokenReminderCursor(100, 76, 2), 0)
}

export function registerCorePolicyContracts(name, binding) {
  test(`${name} chooses one notice for crossed tool or token budget thresholds`, () => checkBudgetReminders(binding))
  registerRuntimePolicyContracts(name, binding)
  test(`${name} preserves catalog revision, expiry, stale grace, and retry precedence`, () => checkCatalog(binding))
  test(`${name} preserves finalization and unanswered-input decision phases`, () => checkFinalization(binding))
  test(`${name} preserves deep-mode lazy callback order and error identity`, () => checkDeepMode(binding))
  test(`${name} keeps an incomplete unchanged-answer marker out of emitted text`, () => checkAnswerDirectives(binding))
  test(`${name} isolates forked history admission and keeps UTF-16 compaction keys`, () => checkHistory(binding))
  test(`${name} plans history tool pairing and orphan removal`, () => checkToolPairing(binding))
  test(`${name} preserves skill discovery admission precedence`, () => checkSkills(binding))
  test(`${name} restores team synthesis capacity after worker progress`, () => checkTeamSynthesis(binding))
  test(`${name} preserves lazy context section retraction`, () => checkContextSection(binding))
  test(`${name} preserves protected delivery budgets and bounded retries`, () => checkDelivery(binding))
  test(`${name} preserves scheduler pressure, retry, and terminal acknowledgment decisions`, () => {
    checkDeliveryScheduler(binding)
  })
  test(`${name} preserves embedding dispatch ordinals and abort and failure precedence`, () => {
    checkEmbeddingLimiter(binding)
  })
  test(`${name} accepts ordered unique evidence lines and preserves diagnostic context`, () => {
    checkEvidenceSelection(binding)
  })
  test(`${name} preserves usage policy and durable ledger delivery precedence`, () => checkLedger(binding))
  test(`${name} preserves output schema support and exhaustion precedence`, () => checkOutputSchema(binding))
  test(`${name} keeps an assembly slot open before committing its final payload`, () => checkAssembly(binding))
  test(`${name} counts persisted image bytes without duplicating logical pruning`, () => checkImageRetention(binding))
  test(`${name} preserves compaction headroom and milestone cost thresholds`, () => checkCompactionBudget(binding))
  test(`${name} estimates context and message costs in one projection`, () => checkContextEstimate(binding))
  test(`${name} preserves compaction pressure cooldowns and overflow carry`, () => checkCompactionState(binding))
}
