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
const nativeOnlyExports = new Set(['toolArgumentFingerprintText', 'toolTextWindowText', 'nativeSdkAbi'])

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
  assert.throws(() => binding.projectStreamBlocks(Uint8Array.of(1), Infinity), /unknown stream block projection/)
  assert.equal(binding.toolArgumentFingerprint(Uint16Array.of(0xd800)), '1:190qvz:57fp48')
  assert.deepEqual(binding.projectToolRepeats(Uint32Array.of(4, 4, 4, 1, 4), 2), Float64Array.of(3, 4, 1, 1))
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
    .sort()
  const wasmNames = Object.keys(wasm).filter(name => !wasmSetup.has(name)).sort()
  assert.deepEqual(nativeNames, wasmNames)
})

for (const [name, binding] of [['native', native], ['wasm', wasm]]) {
  test(`${name} rejects invalid feedback without advancing`, () => checkTurn(binding))
  test(`${name} validates round policy flags`, () => checkRoundPolicy(binding))
  test(`${name} preserves tool policy and reservation codes`, () => checkTools(binding))
  test(`${name} preserves stream counters after invalid feedback`, () => checkStream(binding))
  test(`${name} accepts shared arrays and keeps memory state on rejected commit`, () => checkMemory(binding))
  test(`${name} preserves distinct UTF-16 wait graph keys`, () => checkWaitGraph(binding))
  test(`${name} preserves historical tool ids within the captured append prefix`, () => checkAssistantToolIds(binding))
  test(`${name} preserves mailbox reservations across a clear`, () => checkMailbox(binding))
  test(`${name} preserves overlapping provider cooldown generations`, () => checkRouting(binding))
  test(`${name} classifies provider failures with exact precedence`, () => checkFailoverClassification(binding))
  test(`${name} projects typed buffers and preserves UTF-16 fingerprints`, () => checkProjections(binding))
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
  assert.deepEqual(native.toolTextWindowText('\ud800\u{1f9ea}\udc00', 0.5), Uint32Array.of(1, 3))
})

test('native snapshots the actual typed view without a global process', () => checkNativeTypedArrays(native))
