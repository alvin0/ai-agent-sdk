import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import test from 'node:test'
import { pathToFileURL } from 'node:url'
import { registerCorePolicyContracts } from './core-policy-contracts.mjs'
import { checkNativeTypedArrays } from './runtime-policy-contracts.mjs'
import { nativeCompanionExports } from './companion-exports.mjs'
import { nativeWireExports } from './wire-exports.mjs'

const nativeFile = process.env.SDK_RUST_BINDINGS_NATIVE ?? process.argv[2]
const wasmDirectory = process.env.SDK_RUST_BINDINGS_WASM ?? process.argv[3]
assert(nativeFile && wasmDirectory, 'Expected native addon path and generated WASM directory')
const native = createRequire(import.meta.url)(resolve(nativeFile))
const wasm = await import(pathToFileURL(resolve(wasmDirectory, 'sdk.js')).href)
const wasmBytes = await readFile(resolve(wasmDirectory, 'sdk_bg.wasm'))
wasm.initSync({ module: new WebAssembly.Module(wasmBytes) })

const feedback = [0, 3, 2, 2, 2, 1, 2, 2]
const actions = [1, 2, 3, 4, 5, 6, 7, 8]
const invalidFeedback = [NaN, Infinity, -Infinity, 0.5, 256, 2 ** 32, -1]
const wasmSetup = new Set(['default', 'initSync'])
const nativeOnlyExports = new Set([
  'embeddingSpaceIdText', 'embeddingSpacesEqualText',
  'addUsageCounterSetsPacked', 'agentDefinitionStringValid', 'agentMarkerCheckText', 'agentMarkerProjectText',
  'compactablePrefixLengthText', 'deliveryAckIdsText', 'estimateContextCostPacked', 'estimateContextCostPackedHeader',
  'estimateContextCostPackedSparse',
  'jsonWriteLocationText', 'nativeSdkAbi', 'planHistoryToolPairingText',
  'projectHistoryIndexesText', 'redactObservationTextString', 'toolArgumentFingerprintText', 'toolTextWindowText',
])

function withState(State, args, run) {
  const state = new State(...args)
  try {
    return run(state)
  } finally {
    state.free?.()
  }
}

function checkTurn({ TurnDriver }) {
  withState(TurnDriver, [], driver => {
    assert.throws(() => driver.advance(3), /cannot follow/)
    for (const value of invalidFeedback) {
      assert.throws(() => driver.advance(value), /invalid turn feedback/)
    }
    assert.deepEqual(feedback.map(value => driver.advance(value)), actions)
    assert.throws(() => driver.advance(1), /cannot follow/)
  })
}

function checkRoundPolicy(binding) {
  assert.equal(binding.roundDecision(0), 7)
  assert.equal(binding.turnExhaustion(-0), 0)
  assert.equal(binding.toolRoundStop(0), 0)
  assert.equal(binding.turnStepsAvailable(true, 1, 2, false), true)
  assert.equal(binding.turnStepsAvailable(true, 1, 2, true), false)
  assert.throws(() => binding.roundDecision(512))
  assert.throws(() => binding.turnExhaustion(1.5))
  assert.throws(() => binding.toolRoundStop(16))
}

function checkTools(binding) {
  assert.equal(binding.preToolPolicy('ask'), 2)
  assert.equal(binding.approvalPolicy('allow\0'), 3)
  assert.equal(binding.postToolPolicy('replace'), 1)
  assert.equal(binding.toolScheduleAction(2, 1, 1, 2), 3)
  assert.equal(binding.toolScheduleAction(1, 1, 1, 2), 4)
  assert.throws(() => binding.toolScheduleAction(1.5, 0, 1, 2), /invalid tool scheduling mode/)
  withState(binding.ToolAdmission, [1], admission => {
    assert.equal(admission.reserve(false), true)
    assert.equal(admission.reserve(false), false)
    admission.settle(false, false)
    assert.equal(admission.reserve(false), true)
    admission.settle(false, true)
    assert.equal(admission.budgeted, 1)
    assert.equal(admission.reserve(true), true)
    admission.settle(true, true)
    assert.equal(admission.budgeted, 1)
  })
}

function checkStream({ StreamAdmission }) {
  withState(StreamAdmission, [6, 100], state => {
    assert.throws(() => state.accept(200, 3.5, 0), /unknown stream chunk kind/)
    assert.equal(state.accept(5, 2, NaN), 0)
    assert.equal(state.accept(5, 1, NaN), 1)
    assert.equal(state.accept(5, 1, -0), 0)
    assert.equal(state.accept(5, 3, 0), 0)
    assert.equal(state.accept(5, 1, 0), 4)
  })
  withState(StreamAdmission, [6, 100], state => {
    assert.equal(state.check(5), 0)
    assert.equal(state.observe(2), 0)
    assert.equal(state.observe(1), 1)
    assert.equal(state.observe(1, NaN), 0)
    assert.equal(state.observe(1, Number.MAX_SAFE_INTEGER), 0)
    assert.equal(state.observe(2, Number.MAX_SAFE_INTEGER), 0)
    assert.equal(state.observe(1, Number.MAX_SAFE_INTEGER), 1)
    assert.equal(state.observe(3), 0)
    assert.equal(state.check(5), 4)
  })
  withState(StreamAdmission, [4, 100], state => {
    assert.equal(state.check(15), 0)
    assert.equal(state.observe(2), 0)
    assert.equal(state.check(15), 0)
    assert.equal(state.observe(1), 1)
    assert.equal(state.check(15), 0)
    assert.equal(state.observe(1, NaN), 0)
    assert.equal(state.check(80), 3)
  })
  withState(StreamAdmission, [5, 100_000], state => {
    assert.equal(state.checkWindow(1, 1), 4 * 65_536 + 65_535)
    assert.equal(state.checkWindow(3, 90_000), 65_536 + 9_999)
    assert.equal(state.observe(3), 0)
    assert.equal(state.checkWindow(1, 9_999), -4)
  })
}

function checkMemory(binding) {
  const prefix = new Float64Array(new SharedArrayBuffer(24))
  prefix.set([1, 3, 5])
  assert.equal(binding.compactablePrefixLength(prefix, new Uint32Array(), 6), 1)
  assert.throws(() => binding.compactablePrefixLength(prefix, Uint32Array.of(0), 6))
  withState(binding.MemoryCapacity, [1, 4, 4], state => {
    const key = 'memory-7'
    assert.equal(state.check(-1, 3, true), 3)
    assert.equal(state.nextId(), 1)
    assert.throws(() => state.commit(false, 5, key))
    assert.equal(state.nextId(), 1)
    assert.equal(state.commit(false, 3, key), 8)
    assert.equal(state.nextId(), 8)
    assert.equal(state.check(-1, 1, false), -3)
    state.forget(3)
    assert.equal(state.check(-1, 4, false), 4)
    assert.equal(state.restore(-1, 5, key), -2)
    assert.equal(state.restore(-1, 4, key), 8)
    state.forget(4)
    assert.equal(state.commitGenerated(false, 3, 8), 9)
  })
  assert.deepEqual(binding.projectHistoryIndexes(3, Uint32Array.of(1, 1, 3, 1, 1)), Uint32Array.of(2, 1))
}

function checkWaitGraph({ WaitGraph }) {
  const loneSurrogate = Uint16Array.of(0xd800)
  const replacement = Uint16Array.of(0xfffd)
  const target = Uint16Array.of(120)
  withState(WaitGraph, [], graph => {
    graph.hold(loneSurrogate, target)
    assert.equal(graph.wouldCycle(target, loneSurrogate), true)
    assert.equal(graph.wouldCycle(target, replacement), false)
    graph.release(loneSurrogate, target)
    assert.equal(graph.wouldCycle(target, loneSurrogate), false)
  })
}

function checkAssistantToolIds({ AssistantToolIdIndex }) {
  withState(AssistantToolIdIndex, [], ids => {
    const surrogate = Uint16Array.of(0xd800)
    const replacement = Uint16Array.of(0xfffd)
    ids.record(surrogate, 4)
    ids.record(replacement, 5)
    ids.record(surrogate, 8)
    assert.equal(ids.hasAt(surrogate, 3.9), false)
    assert.equal(ids.hasAt(surrogate, 4), true)
    assert.equal(ids.hasAt(replacement, 4), false)
    assert.equal(ids.hasAt(replacement, 5), true)
    assert.equal(ids.hasAt(replacement, NaN), false)
    if (ids.recordText !== undefined) {
      ids.recordText('\udc00', 2)
      assert.equal(ids.hasAt(Uint16Array.of(0xdc00), 2), true)
      assert.equal(ids.hasTextAt('\ud800', 4), true)
      assert.equal(ids.hasTextAt('\ufffd', 4), false)
    }
  })
}

function checkMailbox({ MailboxBudget }) {
  withState(MailboxBudget, [1, 10, true], state => {
    assert.equal(state.reserve(8), 0)
    assert.equal(state.reserve(1), -1)
    state.accept(6)
    state.release(8)
    assert.equal(state.reserve(11), -1)
    assert.equal(state.reserve(7), 1)
    state.clear()
    assert.equal(state.reserve(1), -1)
    state.release(7)
    assert.equal(state.reserve(10), 0)
  })
}

function checkRouting({ FailoverRoutes }) {
  withState(FailoverRoutes, [3], routes => {
    assert.equal(routes.trip(0, 5, 100), 100)
    const previous = routes.generation(0)
    routes.trip(0, 10, 1)
    routes.succeed(0, previous)
    assert.deepEqual(routes.order(15), Uint32Array.of(1, 2, 0))
    routes.succeed(0, routes.generation(0))
    assert.deepEqual(routes.order(15), Uint32Array.of(0, 1, 2))
  })
}

function checkFailoverClassification({ failoverClassification }) {
  assert.equal(failoverClassification('AUTH_TRANSIENT'), 0)
  assert.equal(failoverClassification('PROVIDER_CREDENTIAL_REAUTH'), 1)
  assert.equal(failoverClassification('QUOTA'), 2)
  assert.equal(failoverClassification('RATE_LIMIT'), 3)
  assert.equal(failoverClassification('INVALID_REQUEST'), 4)
}

function checkProjections(binding) {
  assert.deepEqual(binding.projectStreamBlocks(Uint8Array.of(1, 4, 2, 1, 3), 1), Uint8Array.of(3, 0, 0, 1, 0))
  assert.equal(binding.roundCommentaryEnd(5, 0, 0), 0)
  assert.equal(binding.roundCommentaryEnd(5, 3, 0), 2)
  assert.equal(binding.roundCommentaryEnd(5, 3, 2), 3)
  assert.equal(binding.roundCommentaryEnd(5, 0, 1), 5)
  assert.throws(() => binding.projectStreamBlocks(Uint8Array.of(1), Infinity), /unknown stream block projection/)
  assert.equal(binding.toolArgumentFingerprint(Uint16Array.of(0xd800)), '1:190qvz:57fp48')
  assert.deepEqual(binding.projectToolRepeats(Uint32Array.of(4, 4, 4, 1, 4), 2), Float64Array.of(3, 4, 1, 1))
  assert.deepEqual(binding.planToolRepeatLimit(Uint32Array.of(4, 4, 4, 1, 4), 2, 4), Uint8Array.of(1, 0, 1, 0, 0))
  assert.deepEqual(binding.planToolRepeatLimit(new Uint32Array(), 2, 0), Uint8Array.of(0))
  assert.deepEqual(binding.planToolRepeatLimit(Uint32Array.of(4), 2, 0), Uint8Array.of(0))
  const limits = Uint32Array.of(4, 4, 1, 4)
  assert.deepEqual(binding.planToolRepeatLimit(limits, Infinity, Infinity), Uint8Array.of(1, 1, 0, 0))
  assert.deepEqual(binding.planToolRepeatLimit(limits, NaN, 1), Uint8Array.of(1, 0, 1, 1))
  assert.deepEqual(binding.planToolRepeatLimit(limits, 2, NaN), Uint8Array.of(0, 0, 0, 0))
  assert.deepEqual(binding.repeatedToolSuffixCycle(Uint32Array.of(0, 1, 2, 1, 2, 1, 2), 4), Uint32Array.of(2, 3))
  assert.deepEqual(binding.repeatedToolSuffixCycle(Uint32Array.of(0, 0, 0, 0), NaN), new Uint32Array())
  assert.deepEqual(binding.toolTextWindow(Uint16Array.of(0xd800, 0xd83e, 0xddea, 0xdc00), 0.5), Uint32Array.of(1, 3))
}

function checkAccounting(binding) {
  const missing = -Infinity
  const limit = Number.MAX_SAFE_INTEGER
  const usage = Float64Array.of(-0, 5, missing, 2, missing, 3)
  assert.deepEqual(binding.validateUsageCounters(usage, true), Float64Array.of(-0, 5, 7, 2, missing, 3, 0, 0, 5))
  assert.deepEqual(binding.addUsageCounterSets(usage), Float64Array.of(0, 5, missing, 2, missing, 3, 0))
  assert.equal(binding.sumBudgetBuckets(Float64Array.of(limit, 1)), limit)
  assert.equal(binding.foldUsageBudget(limit, 1, missing), Infinity)
}

function checkSession({ SessionInputAdmission }) {
  withState(SessionInputAdmission, [], state => {
    assert.equal(state.inFlight(), false)
    assert.throws(() => state.observe(2147483648.5), /invalid session input event/)
    assert.equal(state.inFlight(), false)
    assert.equal(state.observe(0), false)
    assert.equal(state.inFlight(), true)
    state.recordQueued(false)
    assert.equal(state.pending(), 1)
    assert.equal(state.claimExtending(), false)
    state.recordQueued(true)
    assert.equal(state.pending(), 2)
    assert.equal(state.claimExtending(), true)
    state.clearQueued()
    state.setRound(true)
    assert.equal(state.observe(3), true)
    assert.equal(state.pending(), 0)
  })
}

function checkTaskGraph(binding) {
  assert.equal(binding.taskEdit(0, 0, 1), 8)
  assert.equal(binding.taskEdit(2, 1, 1), 2)
  const offsets = Uint32Array.of(0, 1, 2)
  assert.equal(binding.checkTaskGraph(offsets, Uint32Array.of(1, 0)), 1)
  assert.equal(binding.checkTaskGraph(offsets, Uint32Array.of(2 ** 32 - 1, 0)), -1)
  assert.throws(() => binding.checkTaskGraph(offsets, Uint32Array.of(1)), /invalid collaboration task graph/)
}

function checkRetry(binding) {
  assert.equal(binding.retryAdmission(4, 0, 1), 2)
  assert.equal(binding.retryAdmission(7, 0, 1), 0)
  assert.equal(binding.retryDelayPlan(false, 75, 50), -1)
  assert.equal(binding.retryDelayPlan(true, 75, 50), 0)
  assert.equal(binding.retryBackoffDelay(Float64Array.of(100, 1000, 0.5, 3, 0.5)), 400)
  assert.throws(() => binding.retryBackoffDelay(Float64Array.of(100, 1000, 0.5, 3.5, 0.5)), /integer exponent/)
}

function checkWorker(binding) {
  const slash = '/'.charCodeAt(0)
  const backslash = '\\'.charCodeAt(0)
  const normalized = binding.normalizeWriteScope(Uint16Array.of(97, backslash, 0xd800))
  assert.deepEqual(normalized, Uint16Array.of(97, slash, 0xd800))
  assert.throws(() => binding.normalizeWriteScope(Uint16Array.of(slash, 97)), /workspace-relative/)
  const requested = Uint32Array.of(1, 97, 1, 98, 3, 97, slash, 99)
  assert.deepEqual(binding.conflictingWriteScopes(requested, Uint32Array.of(1, 97)), Uint32Array.of(0, 2))
  assert.throws(() => binding.conflictingWriteScopes(Uint32Array.of(2, 97), new Uint32Array()))
  assert.equal(binding.managedWorkerState(0), 5)
  assert.equal(binding.managedWorkerState(4), 2)
}

function checkAttempts(binding) {
  withState(binding.ModelAttemptSequence, [], sequence => {
    assert.equal(sequence.usageTarget(0, 0), 0)
    assert.equal(sequence.reserve(), 1)
    assert.equal(sequence.reserve(), 2)
    assert.equal(sequence.usageTarget(0, 0), 2)
    assert.equal(sequence.usageTarget(1, 1), 1)
    assert.equal(sequence.usageTarget(2, 1), 0)
  })
  assert.equal(binding.terminalAttemptCoverage(true, false, true), 3)
  assert.equal(binding.terminalAttemptCoverage(false, true, true), 2)
  assert.equal(binding.supplementedAttemptCoverage(0, false, true), 1)
  assert.equal(binding.supplementedAttemptCoverage(2, true, true), 1)
}

function checkEmbedding({ EmbeddingBatchPlanner }) {
  assert.throws(() => new EmbeddingBatchPlanner(0, 11, 40), /embedding batch limits/)
  withState(EmbeddingBatchPlanner, [2, 11, 40], planner => {
    assert.equal(planner.offer(8, 12), false)
    assert.equal(planner.offer(4, 5), true)
    assert.deepEqual(planner.totals(true), Float64Array.of(8, 12))
    assert.deepEqual(planner.totals(false), Float64Array.of(4, 5))
    assert.equal(planner.offer(1, 8), false)
    assert.equal(planner.offer(2, 9), true)
    assert.deepEqual(planner.totals(true), Float64Array.of(5, 13))
  })
}

function checkEmbeddingRequest(binding) {
  const reads = []
  const read = fact => {
    reads.push(fact)
    return fact === 0
  }
  assert.equal(binding.embeddingRequestCapabilities(1.5, read), 1)
  assert.deepEqual(reads, [])
  assert.equal(binding.embeddingRequestCapabilities(100, read), 2)
  assert.deepEqual(reads, [0, 1])
  assert.equal(binding.embeddingRequestCapabilities(undefined, () => true), 3)
  const failure = { kind: 'capability getter error' }
  assert.throws(() => binding.embeddingRequestCapabilities(undefined, () => { throw failure }), e => e === failure)
  assert.equal(binding.embeddingTokenLimit(5.5), true)
  assert.equal(binding.embeddingTokenLimit(Infinity), false)
  const estimates = Float64Array.of(5.5, 6, NaN, Infinity)
  assert.deepEqual(binding.embeddingTokenViolations(estimates, 5.5), Uint32Array.of(1, 3))
}

function checkLifecycle({ RuntimeLifecycle, RuntimeLeaseState }) {
  withState(RuntimeLifecycle, [], lifecycle => {
    assert.equal(lifecycle.status(), 0)
    assert.equal(lifecycle.finishClose(), 0)
    lifecycle.startClose()
    assert.equal(lifecycle.status(), 1)
    assert.equal(lifecycle.quiescenceDecision(true, true), 2)
    assert.equal(lifecycle.quiescenceDecision(false, true), 1)
    lifecycle.completeQuiescence()
    assert.equal(lifecycle.finishClose(), 1)
    assert.equal(lifecycle.finishClose(), 2)
    assert.equal(lifecycle.status(), 2)
  })
  withState(RuntimeLeaseState, [], lease => {
    assert.equal(lease.isOpen(), true)
    assert.equal(lease.seal(), true)
    assert.equal(lease.seal(), false)
    assert.equal(lease.isOpen(), false)
    assert.equal(lease.completeIfOpen(), false)
    assert.equal(lease.settle(), true)
    assert.equal(lease.settle(), false)
    assert.equal(lease.isSettled(), true)
  })
  withState(RuntimeLeaseState, [], lease => {
    assert.equal(lease.completeIfOpen(), true)
    assert.equal(lease.completeIfOpen(), false)
  })
}

test('native and WASM have matching required JavaScript exports', () => {
  const nativeNames = Object.keys(native)
    .filter(name => !nativeOnlyExports.has(name) && !nativeWireExports.has(name) && !nativeCompanionExports.has(name))
    .map(name => name === 'embeddingSpaceMatchesText' ? 'embeddingSpaceMatches' : name)
    .sort()
  const wasmNames = Object.keys(wasm).filter(name => !wasmSetup.has(name)).sort()
  assert.deepEqual(nativeNames, wasmNames)
})

test('embedding space matching preserves UTF-16 units on Native and WASM', () => {
  const text = 'space\ud800'
  const units = Uint16Array.of(0x73, 0x70, 0x61, 0x63, 0x65, 0xd800)
  assert.equal(native.embeddingSpaceMatchesText(text, text), true)
  assert.equal(native.embeddingSpaceMatchesText(text, 'space\ufffd'), false)
  assert.equal(wasm.embeddingSpaceMatches(units, units), true)
  assert.equal(wasm.embeddingSpaceMatches(units, Uint16Array.of(0x73, 0x70, 0x61, 0x63, 0x65, 0xfffd)), false)
})

test('delivery acknowledgment uses identical typed identifiers on Native and WASM', () => {
  const allowed = Uint16Array.of(1, 0xd800, 1, 0xfffd)
  for (const binding of [native, wasm]) {
    assert.equal(binding.deliveryAckIds(allowed, Uint16Array.of(1, 0xd800)), true)
    assert.equal(binding.deliveryAckIds(allowed, Uint16Array.of(1, 0xd800, 1, 0xd800)), false)
    assert.equal(binding.deliveryAckIds(allowed, Uint16Array.of(1, 0xd801)), false)
  }
})

test('agent definition policies preserve ordered reads and exact UTF-16', () => {
  for (const binding of [native, wasm]) {
    assert.equal(binding.agentDefinitionTextValid(Uint16Array.of(65, 95, 57), true), true)
    assert.equal(binding.agentDefinitionTextValid(Uint16Array.of(65, 10), true), false)
    assert.equal(binding.agentDefinitionTextValid(Uint16Array.of(0xfeff, 0xa0), false), false)
    assert.equal(binding.agentDefinitionTextValid(Uint16Array.of(0xd800), false), true)
    const reads = []
    const outcome = binding.agentDefinitionError((field, step) => {
      reads.push([field, step])
      return step === 0 || step === 2 ? 1 : 0
    })
    assert.equal(outcome, 1)
    assert.deepEqual(reads, [[0, 0], [0, 1], [0, 2], [0, 3]])
    const failure = new Error('definition operand')
    assert.throws(() => binding.agentDefinitionError(() => { throw failure }), error => error === failure)
  }
  assert.equal(native.agentDefinitionStringValid('\ud800', false), true)
})

for (const [name, binding] of [['native', native], ['wasm', wasm]]) {
  test(`${name} rejects invalid feedback without advancing`, () => checkTurn(binding))
  test(`${name} validates round policy flags`, () => checkRoundPolicy(binding))
  test(`${name} preserves tool policy and reservation codes`, () => checkTools(binding))
  test(`${name} preserves stream counters after invalid feedback`, () => checkStream(binding))
  test(`${name} accepts shared arrays and keeps memory state on rejected commit`, () => checkMemory(binding))
  test(`${name} preserves distinct UTF-16 wait graph keys`, () => checkWaitGraph(binding))
  test(`${name} preserves historical tool ids within the captured append prefix`, () => checkAssistantToolIds(binding))
  test(`${name} preserves committed raw task positions on fork and projection removal`, () => {
    withState(binding.HistoryIndex, [], history => {
      history.recordMessage(2)
      assert.equal(history.recordUserInputRange(0, '\u0000\u0001\u0000', 1), true)
      assert.equal(history.taskChangedSince(1), true)
      assert.equal(history.taskChangedSince(2), false)
      const fork = history.fork()
      try {
        fork.removeRange(1, 9)
        assert.equal(fork.taskChangedSince(1), true)
        assert.equal(fork.recordUserInputRange(7, '\u0002\u0003', 8), true)
        assert.equal(fork.taskChangedSince(8), true)
        assert.equal(history.taskChangedSince(8), false)
      } finally {
        fork.free?.()
      }
    })
  })
  test(`${name} uses shared history ranges for terminal and steering queries`, () => {
    withState(binding.HistoryIndex, [], history => {
      assert.equal(history.recordTerminalInputRange(4, '\u0004\u0003', false), 0)
      assert.equal(history.taskChangedSince(5), true)
      assert.equal(history.recordUserInputRange(0, '\u0000\u0001', 5), true)
      assert.equal(history.terminalInputState(false), 1)
      assert.equal(history.recordTerminalInputRange(6, '\u0001', true), 2)
      assert.throws(() => history.recordTerminalInputRange(0xffff_ffff, '\u0004', true), /invalid history input range/)
      assert.throws(() => history.recordTerminalInputRange(7, '☃', true), /invalid history input range/)
      assert.equal(history.terminalInputState(true), 2)
    })
  })
  test(`${name} preserves mailbox reservations across a clear`, () => checkMailbox(binding))
  test(`${name} preserves overlapping provider cooldown generations`, () => checkRouting(binding))
  test(`${name} classifies provider failures with exact precedence`, () => checkFailoverClassification(binding))
  test(`${name} projects typed buffers and preserves UTF-16 fingerprints`, () => checkProjections(binding))
  test(`${name} locates rejected JSON through UTF-16 without changing diagnostics`, () => {
    const content = '\uFEFF["😀", truX]'
    const units = Uint16Array.from({ length: content.length }, (_, index) => content.charCodeAt(index))
    assert.deepEqual(binding.jsonWriteLocation(units, true, NaN), Float64Array.of(1, 12, 0, 13))
    assert.deepEqual(binding.jsonWriteLocation(units, true, Infinity), Float64Array.of(1, Infinity, 0, 13))
  })
  test(`${name} preserves signed zero, absent counters, and saturating usage`, () => checkAccounting(binding))
  test(`${name} retains queued session input across round transitions`, () => checkSession(binding))
  test(`${name} checks task graph references and admission`, () => checkTaskGraph(binding))
  test(`${name} preserves retry admission, delays, and validation`, () => checkRetry(binding))
  test(`${name} normalizes worker write scopes with component boundaries`, () => checkWorker(binding))
  test(`${name} preserves model attempt reservation and evidence rules`, () => checkAttempts(binding))
  test(`${name} separates measured embedding batches and keeps lookahead`, () => checkEmbedding(binding))
  test(`${name} preserves embedding capability precedence and inclusive token ceilings`, () => {
    checkEmbeddingRequest(binding)
  })
  test(`${name} closes and seals host leases exactly once`, () => checkLifecycle(binding))
  registerCorePolicyContracts(name, binding)
}

test('native string fast paths retain UTF-16 identity', () => {
  assert.equal(native.toolArgumentFingerprintText('\ud800'), '1:190qvz:57fp48')
  assert.equal(native.toolArgumentFingerprintText('\ufffd'), '1:x7gylk:6h3o31')
  assert.deepEqual(native.jsonWriteLocationText('["\ud800", truX]', false, NaN), Float64Array.of(1, 10, 0, 11))
  assert.deepEqual(native.toolTextWindowText('\ud800\u{1f9ea}\udc00', 0.5), Uint32Array.of(1, 3))
})

test('native snapshots the actual typed view without a global process', () => checkNativeTypedArrays(native))

test('Native and WASM redact inline credentials over exact UTF-16 units', () => {
  const input = '\ud800Authorization:Bearer hidden; api_key: example\u202f\udc00'
  const expected = '\ud800Authorization=[REDACTED] [REDACTED]; api_key=[REDACTED]\u202f\udc00'
  const units = text => Uint16Array.from({ length: text.length }, (_, index) => text.charCodeAt(index))
  assert.deepEqual(native.redactObservationText(units(input)), units(expected))
  assert.deepEqual(wasm.redactObservationText(units(input)), units(expected))
  assert.equal(native.redactObservationTextString(input), expected)
})

test('native packed usage counters preserve Float64 bit patterns and reject partial rows', () => {
  const values = Float64Array.of(
    -0, 55_296, 55_296, -Infinity, -Infinity, 0,
    Number.MAX_SAFE_INTEGER, 1, NaN, 0, Infinity, 0,
  )
  const words = new Uint16Array(values.buffer)
  const packed = Reflect.apply(String.fromCharCode, undefined, words)
  assert.deepEqual(native.addUsageCounterSetsPacked(packed), native.addUsageCounterSets(values))
  assert.throws(() => native.addUsageCounterSetsPacked(packed.slice(1)), /expected packed usage counter rows/)
})

test('native packed history pairing preserves lone surrogates and zero code units', () => {
  const words = [0, 1, 0, 1, 0, 0xd800, 0xffff, 1, 2, 0xd800, 1, 1, 0xd800, 0]
  assert.deepEqual(
    native.planHistoryToolPairingText(String.fromCharCode(...words)),
    native.planHistoryToolPairing(Uint32Array.from(words)),
  )
})

test('native packed history projection preserves surrogate words and rejects truncated commands', () => {
  const target = 0xd800
  const commands = '\u0001'.repeat(target) + String.fromCharCode(3, 1, target)
  const visible = native.projectHistoryIndexesText(target + 1, commands)
  assert.equal(visible.length, target)
  assert.equal(visible.at(-1), target)
  assert.throws(() => native.projectHistoryIndexesText(2, String.fromCharCode(1, 3, 1)), /invalid history projection metadata/)
})

test('native packed context preserves narrow words and wide floating point operands', () => {
  const narrow = [0, 2, 1, 3, 0xd800, 2, 1, 5, 0, 2, 2, 0]
  const wide = Float64Array.of(20, 4, 1, 6, NaN, 2, 6, Number.MAX_SAFE_INTEGER, 2, 3, 65_536, 2, 10, -0, 2, 0)
  assert.deepEqual(
    native.estimateContextCostPacked(String.fromCharCode(...narrow), false),
    native.estimateContextCost(Float64Array.from(narrow)),
  )
  const words = new Uint16Array(wide.buffer)
  const packed = Reflect.apply(String.fromCharCode, undefined, words)
  assert.deepEqual(native.estimateContextCostPacked(packed, true), native.estimateContextCost(wide))
  assert.throws(() => native.estimateContextCostPacked(packed.slice(1), true), /expected packed context cost words/)
})

test('Native compaction transfer preserves UTF-16 tool identifiers and validates tool metadata', () => {
  const costs = Float64Array.of(3, 3, 3, 3, 3)
  const blocks = Uint32Array.of(0, 0xd800, 0, 2, 0xd800, 1, 3, 0xd800, 0)
  const packed = String.fromCharCode(...blocks)
  for (const retain of [1, 7, Infinity, NaN]) {
    assert.equal(
      native.compactablePrefixLengthText(costs, packed, retain), native.compactablePrefixLength(costs, blocks, retain),
    )
  }
  assert.throws(() => native.compactablePrefixLengthText(costs, packed.slice(1), 7), /invalid compaction tool blocks/)
})

test('native context binding preserves exact scalar headers and validates its narrow body', () => {
  const body = [1, 3, 0xd800, 2, 2, 0]
  const packed = String.fromCharCode(...body)
  for (const system of [65_536, Number.MAX_SAFE_INTEGER, Number.MIN_VALUE, -0, NaN, Infinity, -Infinity]) {
    assert.deepEqual(
      native.estimateContextCostPackedHeader(packed, system, 1, 1),
      native.estimateContextCost(Float64Array.of(system, 1, 1, ...body)),
    )
  }
  for (const count of [-1, 1.5, 65_536, Number.MAX_SAFE_INTEGER + 1]) {
    assert.throws(
      () => native.estimateContextCostPackedHeader(packed, 65_536, count, 1), /invalid context token cost program/,
    )
  }
  assert.throws(
    () => native.estimateContextCostPackedHeader(packed.slice(1), 65_536, 1, 1), /invalid context token cost program/,
  )
})

test('Native context sparse words preserve exact values and reject malformed offsets', () => {
  const wide = Float64Array.of(Number.MAX_SAFE_INTEGER, 65_537)
  const bits = new Uint16Array(wide.buffer)
  const body = String.fromCharCode(6, 0, 3, 0, 2, 0)
  const packed = String.fromCharCode(2, 1, 0, 3, 0, ...bits) + body
  assert.deepEqual(
    native.estimateContextCostPackedSparse(packed, 80_000, 1, 1),
    native.estimateContextCost(Float64Array.of(80_000, 1, 1, 6, wide[0], 3, wide[1], 2, 0)),
  )
  for (const offsets of [[1, 0, 1, 0], [3, 0, 1, 0], [1, 0, 7, 0]]) {
    const invalid = String.fromCharCode(2, ...offsets, ...bits) + body
    assert.throws(() => native.estimateContextCostPackedSparse(invalid, 80_000, 1, 1), /expected sparse/)
  }
})

test('Native and WASM diagnose ring admission and exact byte eviction', () => {
  for (const binding of [native, wasm]) {
    assert.throws(() => new binding.DiagnosticRingBudget(0, 30), /invalid delivery budget state/)
    assert.throws(() => new binding.DiagnosticRingBudget(1.5, 30), /invalid delivery budget state/)
    withState(binding.DiagnosticRingBudget, [3, 30], ring => {
      assert.deepEqual([ring.record(4), ring.record(3), ring.record(10), ring.record(3)], [0, 0, 0, 1])
      assert.deepEqual(ring.counters(), Float64Array.of(16, 1, 4))
      assert.equal(ring.record(25), 2)
      assert.equal(ring.record(31), -1)
      assert.throws(() => ring.record(NaN), /invalid delivery budget state/)
      assert.deepEqual(ring.counters(), Float64Array.of(28, 3, 17))
    })
  }
})
