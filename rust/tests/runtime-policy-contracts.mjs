import assert from 'node:assert/strict'
import test from 'node:test'

export function checkNativeTypedArrays(native) {
  const local = Float64Array.of(1000, 2, 3, 4, 5, 1000).subarray(1, 5)
  const sharedBacking = new Float64Array(new SharedArrayBuffer(64))
  const shared = sharedBacking.subarray(2, 6)
  shared.set(local)
  const emptyBlocks = new Uint32Array()
  const savedProcess = globalThis.process
  try {
    globalThis.process = undefined
    for (const view of [local, shared]) {
      Object.defineProperty(view, 'length', { get: () => assert.fail('Unexpected JS length accessor') })
      Object.defineProperty(view, 'buffer', { get: () => assert.fail('Unexpected JS buffer accessor') })
      assert.equal(native.sumBudgetBuckets(view), 14)
      assert.equal(native.compactablePrefixLength(view, emptyBlocks, 9), 2)
    }
  } finally {
    globalThis.process = savedProcess
  }
  const detached = Float64Array.of(4, 7)
  structuredClone(detached.buffer, { transfer: [detached.buffer] })
  assert.equal(native.compactablePrefixLength(detached, emptyBlocks, 3), 0)
}

function checkTraceIndex({ TraceIndex }) {
  const index = new TraceIndex()
  const empty = new Uint16Array()
  const parent = Uint16Array.of(0xd800)
  const child = Uint16Array.of(0xfffd)
  try {
    assert.equal(index.open(parent, empty), 0)
    assert.equal(index.open(child, parent), 1)
    assert.equal(index.open(parent, parent), 3)
    assert.equal(index.latest(parent), 3)
    assert.equal(index.latest(child), 2)
    assert.equal(index.latest(Uint16Array.of(0xdc00)), 0)
    if (index.openText !== undefined) {
      assert.equal(index.openText('\udc00', '\ud800'), 3)
      assert.equal(index.latestText('\udc00'), 4)
    }
  } finally {
    index.free?.()
  }
}

function checkSkillActivation(binding) {
  assert.equal(binding.skillActivationTransition(false, true), 0)
  assert.equal(binding.skillActivationTransition(true, false), 1)
  assert.equal(binding.skillActivationTransition(true, true), 2)
  assert.equal(binding.skillRestoreDecision(false, true, true), 0)
  assert.equal(binding.skillRestoreDecision(true, false, false), 1)
  assert.equal(binding.skillRestoreDecision(true, true, false), 2)
  assert.equal(binding.skillRestoreDecision(true, true, true), 3)
  assert.equal(binding.skillLocatorRevisionsEqual(Float64Array.of(4, 1, 2, -0, 4, 1, 2, 0), 4), false)
  assert.equal(binding.skillLocatorRevisionsEqual(Float64Array.of(4, 1, 2, -0, 4, 1, 2, -0), 4), true)
}

function checkCompactionWindows(binding) {
  assert.deepEqual(binding.planCompactionPrune(1, Uint32Array.of(3)), Float64Array.of(3, 1, 1, 1, 0))
  const cuts = binding.planCompactionReplay(4, 4, Float64Array.of(0, 7, 1, 8))
  assert.deepEqual(cuts, Float64Array.of(0, 1, 4, 0, 4, 0, 0))
}

function checkCompactionPrefix({ compactablePrefixLength }) {
  const estimates = Float64Array.of(4, 5, 6, 7, 8)
  const empty = new Uint32Array()
  assert.equal(compactablePrefixLength(estimates, empty, 15), 3)
  assert.equal(compactablePrefixLength(estimates, Uint32Array.of(1, 1, 0, 4, 1, 1), 15), 1)
  assert.equal(compactablePrefixLength(estimates, Uint32Array.of(4, 1, 1), 15), 0)
  assert.equal(compactablePrefixLength(estimates, empty, Infinity), 1)
  assert.equal(compactablePrefixLength(estimates, empty, NaN), 1)
  assert.throws(() => compactablePrefixLength(estimates, Uint32Array.of(5, 1, 0), 1), /invalid compaction tool blocks/)
}

function checkUsageRollups(binding) {
  const missing = -Infinity
  const rows = Float64Array.of(1, missing, 1, missing, missing, missing, missing, 2, missing, missing, missing, missing)
  const merged = Float64Array.of(1, 2, missing, missing, missing, missing, 0, 4, 0, 1)
  assert.deepEqual(binding.mergeUsageCounterRows(rows), merged)
  assert.throws(() => binding.mergeUsageCounterRows(new Float64Array()))
  const coverage = binding.usageCoverageDecisions()
  assert.equal(coverage.length, 16)
  assert.deepEqual([coverage[0], coverage[1], coverage[15], coverage[13], coverage[9]], [3, 0, 2, 1, 4])
  assert.deepEqual(binding.usageCoverageRollup(Float64Array.of(2, 1, 1, 0, 3, 0)), Float64Array.of(2, 0, 1, 0, 0, 1, 1))
  const counts = binding.operationStatusRollup(Uint8Array.of(1, 7, 7, 14))
  assert.deepEqual(counts.slice(0, 18), Float64Array.of(1, 1, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0))
}

function checkObservationKeys({ observationKeyFlags }) {
  assert.equal(observationKeyFlags('password'), 1)
  assert.equal(observationKeyFlags('toolarguments'), 2)
  assert.equal(observationKeyFlags('content-type'), 4)
  assert.equal(observationKeyFlags('unknown'), 0)
}

function checkStandaloneBatch({ standaloneDeliveryBatchPrefix }) {
  const sizes = Float64Array.of(3, 2, 1)
  assert.deepEqual(standaloneDeliveryBatchPrefix(sizes, 2, 7), Float64Array.of(2, 7))
  assert.deepEqual(standaloneDeliveryBatchPrefix(sizes, 2, 4), Float64Array.of(0, 2))
}

function checkRegistry(binding) {
  const topology = new binding.RegistryTopology()
  try {
    assert.equal(topology.get(1), 0)
    assert.equal(topology.set(1, 7), 0)
    assert.equal(topology.set(2, 9), 0)
    assert.equal(topology.set(1, 8), 7)
    assert.deepEqual(topology.ordered(), Uint32Array.of(8, 9))
    assert.equal(topology.remove(1, 7), 0)
    assert.equal(topology.remove(1, 8), 8)
    assert.equal(topology.set(1, 10), 0)
    assert.deepEqual(topology.ordered(), Uint32Array.of(9, 10))
  } finally {
    topology.free?.()
  }
  const words = Uint32Array.of(3, 0, 1, 1, 2, 2, 3)
  assert.equal(binding.selectRegistryModel(words, 1, false), 1)
  assert.equal(binding.selectRegistryModel(words, 0, false), 2)
  assert.equal(binding.selectRegistryModel(words, 1, true), 3)
  assert.equal(binding.selectRegistryModel(words, 2, false), 4)
  assert.equal(binding.selectRegistryModel(words, 0xffff_ffff, true), 0)
  const withDefault = Uint32Array.of(3, 3, 1, 1, 2, 2, 3)
  assert.equal(binding.selectRegistryModel(withDefault, 0, false), 5)
}

function checkHistoryMetadata(binding) {
  assert.equal(binding.validateHistoryMetadata(4, Float64Array.of(7, 7, NaN, 0)), 2)
  assert.equal(binding.validateHistoryMetadata(4, Float64Array.of(7, 8, 10, 11)), 5)
  assert.equal(binding.validateHistoryMetadata(6, Float64Array.of(-Infinity, 200, 1, -Infinity)), 5)
  assert.equal(binding.validateHistoryMetadata(6, Float64Array.of(-Infinity, 200, 1, 1)), 6)
  assert.throws(() => binding.validateHistoryMetadata(99, new Float64Array()))
}

function checkEmbeddingVectorAndStep(binding) {
  assert.deepEqual(binding.embeddingVectorPolicy(), Uint8Array.of(0, 1, 2, 3, 4, 3))
  assert.equal(binding.embeddingVectorNumberMatches(-0), true)
  assert.equal(binding.embeddingVectorNumberMatches(1.25), false)
  assert.equal(binding.embeddingVectorNumberMatches(Infinity), false)
  assert.equal(binding.embeddingVectorNumberMatches(-0, 0), true)
  assert.equal(binding.embeddingVectorNumberMatches(NaN, NaN), false)
  assert.equal(binding.embeddingVectorNumberMatches(2, 3), false)
  const failure = { message: 'unexpected remainder read' }
  const remainder = () => { throw failure }
  assert.equal(binding.stepReminderDue(0, remainder), false)
  assert.equal(binding.stepReminderDue(1, () => 2), true)
  assert.equal(binding.stepReminderDue(1, () => 2.25), false)
  assert.throws(() => binding.stepReminderDue(1, remainder), error => error === failure)
}

function checkTeamSettlement(binding) {
  const recipient = 1
  const other = 2
  const worker = 42
  const claims = new binding.TeamResultClaims()
  const retry = new binding.TeamProgressRetry(2)
  try {
    assert.equal(claims.claim(recipient, worker, 1), true)
    assert.equal(claims.claim(recipient, worker, 1), false)
    assert.equal(claims.claim(recipient, worker, 2), true)
    assert.equal(claims.release(recipient, worker, 1), 0)
    assert.equal(claims.isClaimed(recipient, worker, 2), true)
    assert.equal(claims.claim(recipient, worker + 1, 2), true)
    assert.equal(claims.release(recipient, worker, 2), 1)
    assert.equal(claims.release(recipient, worker, 2), 0)
    assert.equal(claims.release(recipient, worker + 1, 2), 2)
    assert.equal(claims.claim(recipient, worker, 2), true)
    assert.equal(claims.claim(other, worker, 2), true)
    claims.forgetRecipient(other)
    assert.equal(claims.isClaimed(other, worker, 2), false)
    assert.equal(claims.isClaimed(recipient, worker, 2), true)
    assert.equal(claims.claim(other, worker, 2), true)
    assert.equal(claims.claim(other, worker + 1, 2), true)
    assert.deepEqual(claims.forgetWorker(worker), Float64Array.of(recipient))
    assert.equal(claims.isClaimed(recipient, worker, 2), false)
    assert.equal(claims.isClaimed(other, worker + 1, 2), true)
    assert.equal(retry.failed(), false)
    retry.delivered()
    assert.equal(retry.failed(), false)
    assert.equal(retry.failed(), true)
  } finally {
    claims.free?.()
    retry.free?.()
  }
  assert.equal(binding.teamProgressDelay(100, 96, 100), 4)
  assert.equal(binding.managedSettlementBudget(49152, 8), 5760)
}

function checkEmbeddingUsage(binding) {
  const validate = binding.normalizeEmbeddingUsage
  assert.deepEqual(validate(-0, undefined), Float64Array.of(-0, NaN, 0))
  assert.deepEqual(validate(4, 3), Float64Array.of(4, NaN, 2))
  assert.deepEqual(validate(undefined, 4), Float64Array.of(NaN, 4, 0))
  assert.deepEqual(validate(Infinity, -Infinity), Float64Array.of(NaN, NaN, 7))
  assert.deepEqual(validate(NaN, 0.5), Float64Array.of(NaN, NaN, 3))
  const once = binding.embeddingUsageRollupOnce
  const words = Float64Array.of(2, 4, 3, 1, 2, -Infinity, -Infinity, 0, 0, 2, 2, 6)
  assert.deepEqual(once(5, 2, words), Float64Array.of(1, 1, 4, 4, NaN, 2, 2, 1))
  assert.throws(() => once(5, 1.5, words), /invalid embedding usage rows/)
  assert.throws(() => once(5, 129, words), /invalid embedding usage rows/)
  assert.throws(() => once(2000, 0, new Float64Array(1025)), /invalid embedding usage rows/)
  const rollup = new binding.EmbeddingUsageRollup(5)
  try {
    const missing = -Infinity
    assert.throws(() => rollup.offer(Float64Array.of(9, 3, 4, 1, 1, 2, 3, 8)), /invalid embedding usage rows/)
    assert.deepEqual(rollup.offer(Float64Array.of(1, -0, missing, 1, 2, 4, 3, 1)), Uint8Array.of(0, 2))
    assert.deepEqual(rollup.offer(Float64Array.of(2, 11, 11, 0, Infinity, Infinity, 5, 1)), Uint8Array.of(1, 2))
    rollup.addIndexes(Float64Array.of(-0, 0, 2, 2, 7, -1, 1.5, NaN))
    assert.deepEqual(rollup.finish(4), Float64Array.of(1, 2, 5, 4, NaN, 2))
  } finally {
    rollup.free?.()
  }
}

function checkRetryStream(binding) {
  assert.equal(binding.retryAttemptOpening(2, false, false), 2)
  assert.equal(binding.retryAttemptOpening(0, true, true), 4)
  const prefix = new binding.RetryReasoningPrefix(1)
  try {
    assert.equal(prefix.hold(fact => Number(fact === 0)), true)
    assert.equal(prefix.hold(fact => Number(fact === 0)), false)
    assert.throws(() => prefix.hold(() => prefix.hold(() => 0)), /borrow/i)
  } finally {
    prefix.free?.()
  }
}

function checkNativeRetryDelta(binding) {
  const Prefix = binding.RetryReasoningPrefix
  assert.equal(typeof Object.getOwnPropertyDescriptor(Prefix.prototype, 'holdDelta')?.value, 'function')
  const prefix = new Prefix(2)
  try {
    assert.equal(prefix.holdDelta(), true)
    assert.throws(() => prefix.hold(() => prefix.holdDelta()), /borrow/i)
    assert.equal(prefix.hold(fact => Number(fact === 0)), true)
    assert.equal(prefix.holdDelta(), false)
  } finally {
    prefix.free?.()
  }
}

function checkTeamPolicy(binding) {
  const wake = new binding.TeamWakeState()
  try {
    assert.equal(wake.request(3, false), true)
    assert.equal(wake.request(5, true), false)
    wake.consume(3)
    assert.equal(wake.pending(), true)
    assert.equal(wake.cancelRemaining(false), true)
    assert.equal(wake.confirmIdle(5), true)
    assert.equal(wake.cancelRemaining(true), false)
  } finally {
    wake.free?.()
  }
  const reads = []
  assert.equal(binding.teamProgressDecision(1, fact => {
    reads.push(fact)
    return fact === 1
  }), 2)
  assert.deepEqual(reads, [0, 1])
  assert.equal(binding.teamProgressStopBlocks('closed'), true)
  assert.equal(binding.teamProgressStopBlocks('settled'), false)
  assert.equal(binding.teamProgressReportAction(true, 4, 4), 1)
}

function checkMemoryRendering(binding) {
  const rows = Float64Array.of(3, 2, 0, 3, 0, 2, 5, 2)
  const reads = []
  const plan = binding.planMemoryRender(15, rows, index => {
    reads.push(index)
    return [5, 2, 8, 2][index]
  })
  assert.deepEqual(plan, Float64Array.of(1, 2, 0, 0, 2, 3, 2, 2))
  assert.deepEqual(reads, [1, 2])
  const single = Float64Array.of(0, 3)
  assert.deepEqual(binding.planMemoryRender(3, single, () => 2), Float64Array.of(0, 0, 0, 1))
  assert.deepEqual(binding.planMemoryRender(0, single, () => assert.fail('empty rendering read')), new Float64Array())
  const failure = 7
  assert.throws(() => binding.planMemoryRender(15, rows, () => { throw failure }), error => error === failure)
  assert.equal(binding.compactionPressureBackoff(1000, 1350, 1200, 1000), 1)
  assert.equal(binding.compactionPressureBackoff(1000, 1350, 1200, 400), 2)
  assert.equal(binding.compactionPressureBackoff(1000, 1600, 1200, 400), 0)
  assert.equal(binding.compactionPressureBackoff(NaN, NaN, 1200, 400), 0)
}

function checkModelLimits(binding) {
  assert.equal(binding.modelDefaultOutput(128, 64, 65), 64)
  assert.equal(binding.modelDefaultOutput(128, 64, 64), Infinity)
  assert.equal(binding.modelDefaultOutput(16, Infinity, Infinity), 16)
  assert(Object.is(binding.modelDefaultOutput(0, -0, 4), -0))
  assert.equal(binding.modelTokenLimitExceeded(64, 64, false), false)
  assert.equal(binding.modelTokenLimitExceeded(64, 64, true), true)
  assert.equal(binding.modelTokenLimitExceeded(NaN, 64, true), false)
  const dispositions = [63, 58, 62, 56, 48, 32, 0].map(flags => binding.finalRoundDisposition(flags))
  assert.deepEqual(dispositions, [1, 2, 3, 4, 5, 6, 0])
  for (const flags of [NaN, 1.5, 64]) assert.throws(() => binding.finalRoundDisposition(flags))
  checkModelInputPlan(binding)
}

function checkModelInputPlan(binding) {
  function check(facts, plan, reads) {
    const actual = []
    const result = binding.modelInputPlan(fact => {
      actual.push(fact)
      return facts[fact]
    })
    assert.equal(result, plan)
    assert.deepEqual(actual, reads)
  }
  check([0, 0, 0, 0], 0, [0, 1, 2, 3])
  check([1, 0, 0, 0], 1, [0, 1, 2, 3, 2])
  check([0, 1, 0, 0], 2, [0, 1, 2, 3, 3])
  check([1, 1, 2, 0], 3, [0, 1, 2, 2, 2, 3, 2, 3])
  check([1, 1, 3, 3], 4, [0, 1, 2, 2, 2])
  check([1, 1, 1, 3], 5, [0, 1, 2, 2, 3, 3, 3])
  check([1, 1, 1, 1], 6, [0, 1, 2, 2, 3, 3, 2])
  check([0, 1, 1, 1], 7, [0, 1, 2, 2, 3, 3, 3])
  const failure = { kind: 'reader-error' }
  assert.throws(() => binding.modelInputPlan(() => { throw failure }), error => error === failure)
}

function checkManagedTeam(binding) {
  const order = new binding.ManagedSpawnOrder()
  const batch = new binding.ManagedBatchState()
  try {
    const first = order.enqueue()
    const second = order.enqueue()
    assert.equal(order.shift(0), -1)
    assert.equal(order.cancel(first), true)
    assert.equal(order.shift(1), second)
    assert.equal(order.shift(1), 0)

    for (const slot of [0, 1, 2, 3]) batch.assign(slot)
    assert.equal(batch.update(0, 3, true), true)
    assert.equal(batch.update(1, 4, false), true)
    assert.equal(batch.update(2, 5, false), true)
    assert.equal(batch.update(1, 3, true), false)
    assert.deepEqual(batch.view(), Uint32Array.of(1, 1, 1, 1, 3, 1, 2))
  } finally {
    order.free?.()
    batch.free?.()
  }

  assert.equal(binding.managedDependenciesReady(0, () => assert.fail('empty dependency read')), true)
  const rows = [[0, 0, 1, 1], [0, 1, 1, 1], [1, 0, 1, 1], [0, 0, 0, 1]]
  const plan = binding.managedDependentReleasePlan(rows.length, (index, fact) => rows[index][fact])
  assert.deepEqual(plan, Uint32Array.of(0))
}

function checkHistoryAndOutstandingInput(binding) {
  assert.deepEqual(binding.allocateHistoryImageOverflow(5, 4, 3), Float64Array.of(5, 1))
  assert.deepEqual(binding.allocateHistoryImageOverflow(5, 1, 3), Float64Array.of(3, 0))
  assert.deepEqual(binding.allocateHistoryImageOverflow(1, 1, 3), Float64Array.of(0, 0))
  const reads = []
  assert.equal(binding.hasOutstandingSessionInput(2, address => {
    reads.push(address)
    return [4, 6, 2].includes(address)
  }), true)
  assert.deepEqual(reads, [4, 5, 6, 7, 0, 2])
  const failure = 51
  assert.throws(() => binding.hasOutstandingSessionInput(2, address => {
    if (address === 5) throw failure
    return address === 4
  }), error => error === failure)
}

function checkCapturedOutputSchema(binding) {
  const minimumInteger = Float64Array.of(6, 2, 1, 4, 18, 7, 8, 3, 0)
  const validate = binding.validateCapturedOutputSchema
  assert.equal(validate(minimumInteger, Float64Array.of(3, 7)), 0)
  assert.equal(validate(minimumInteger, Float64Array.of(3, -1)), 1)
  assert.equal(validate(minimumInteger, Float64Array.of(6, 0)), 1)
  assert.equal(validate(Float64Array.of(6, 1, 31, 0), Float64Array.of(3, 0)), 2)
}

export function registerRuntimePolicyContracts(name, binding) {
  test(`${name} validates captured output schema metadata`, () => checkCapturedOutputSchema(binding))
  test(`${name} preserves history image and outstanding-input traversal`, () => {
    checkHistoryAndOutstandingInput(binding)
  })
  test(`${name} preserves output limits and final-round precedence`, () => checkModelLimits(binding))
  test(`${name} preserves managed team queue and batch transitions`, () => checkManagedTeam(binding))
  test(`${name} preserves retry stream admission and reasoning prefix limits`, () => checkRetryStream(binding))
  if (name === 'native') {
    test('native retry delta admission shares the reader cap and borrow', () => checkNativeRetryDelta(binding))
  } else if (name === 'wasm') {
    test('wasm retains callback-only retry prefix admission', () => {
      assert.equal(Object.getOwnPropertyDescriptor(binding.RetryReasoningPrefix.prototype, 'holdDelta'), undefined)
    })
  }
  test(`${name} preserves team wake ordering and lazy progress decisions`, () => checkTeamPolicy(binding))
  test(`${name} preserves memory rendering and compaction pressure budgets`, () => checkMemoryRendering(binding))
  test(`${name} preserves embedding usage counters, warnings, and totals`, () => checkEmbeddingUsage(binding))
  test(`${name} preserves team settlement receipts and progress budgets`, () => checkTeamSettlement(binding))
  test(`${name} preserves history metadata validation precedence`, () => checkHistoryMetadata(binding))
  test(`${name} preserves embedding vector checks and lazy step reminders`, () => checkEmbeddingVectorAndStep(binding))
  test(`${name} keeps registry insertion order and model selection precedence`, () => checkRegistry(binding))
  test(`${name} preserves standalone delivery batch ceilings`, () => checkStandaloneBatch(binding))
  test(`${name} merges usage rows and rolls up coverage and outcomes`, () => checkUsageRollups(binding))
  test(`${name} classifies observation key privacy and public header facts`, () => checkObservationKeys(binding))
  test(`${name} plans compaction cuts and JSON argument substitutions`, () => checkCompactionWindows(binding))
  test(`${name} retains the requested history suffix and validates tool pairing`, () => checkCompactionPrefix(binding))
  test(`${name} links repeated and distinct UTF-16 trace IDs`, () => checkTraceIndex(binding))
  test(`${name} preserves skill activation precedence and signed revision values`, () => checkSkillActivation(binding))
}
