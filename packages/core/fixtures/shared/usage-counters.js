function verifyValidation(validateUsageCounters) {
  const validation = validateUsageCounters({
    inputTokens: -0,
    outputTokens: 1,
    totalTokens: 0,
    get cacheReadTokens() { throw new Error('unreadable usage') },
    reasoningTokens: 2,
  }, true)
  if (!Object.is(validation.reported.inputTokens, -0) || validation.complete || validation.overflow
    || validation.invalidFields.join(',') !== 'cacheReadTokens,totalTokens,reasoningTokens') {
    throw new Error('usage validation changed getter, signed zero or relationship semantics')
  }

  const derived = validateUsageCounters({ inputTokens: 7, outputTokens: 3, cacheReadTokens: 1 }, true)
  if (!derived.complete || derived.reported.totalTokens !== 11
    || Object.keys(derived.reported).join(',') !== 'inputTokens,outputTokens,cacheReadTokens,totalTokens') {
    throw new Error('usage validation changed derived totals or property order')
  }
}

function verifyFailedBatch(addUsageCounters) {
  let readAfterInvalid = false
  try {
    addUsageCounters([
      { inputTokens: Number.NaN },
      { get inputTokens() { readAfterInvalid = true; return 10 } },
    ])
  } catch (error) {
    if (error instanceof TypeError && !readAfterInvalid
      && error.message === 'usage counters must be validated before aggregation') return
    throw error
  }
  throw new Error('usage aggregation did not reject an invalid counter')
}

function verifyLargeBatch(validateUsageCounters, addUsageCounters) {
  const row = validateUsageCounters({ inputTokens: 7, outputTokens: 3, totalTokens: 10 }).reported
  const large = addUsageCounters(Array.from({ length: 200 }, () => row))
  if (large.counters.inputTokens !== 1_400 || large.counters.outputTokens !== 600
    || large.counters.totalTokens !== 2_000 || large.overflow) {
    throw new Error('usage aggregation changed across a large batch')
  }
}

/** Exercises the same assembled public usage API on each SDK runtime. */
export function assertUsageCounters({ validateUsageCounters, addUsageCounters }, { summarizeModelCallUsage }) {
  verifyValidation(validateUsageCounters)
  verifyFailedBatch(addUsageCounters)
  verifyLargeBatch(validateUsageCounters, addUsageCounters)

  const max = Number.MAX_SAFE_INTEGER
  const mixed = addUsageCounters([{ inputTokens: max, totalTokens: max }, { inputTokens: 1, outputTokens: 2 }])
  if (mixed.counters.inputTokens !== max || mixed.counters.outputTokens !== 2
    || mixed.counters.totalTokens !== undefined || !mixed.overflow) {
    throw new Error('usage aggregation changed overflow or partial coverage semantics')
  }

  const usage = summarizeModelCallUsage([{
    reported: { inputTokens: 100 },
    estimated: { totalTokens: 220 },
    attempts: [
      { reported: { inputTokens: 100 }, dispatchState: 'sent', coverage: 'partial' },
      { reported: { totalTokens: 220 }, dispatchState: 'sent', coverage: 'complete' },
      { reported: { totalTokens: 999 }, dispatchState: 'not-sent', coverage: 'not-applicable' },
    ],
    coverage: 'partial',
    authoritative: false,
    possiblyBilledAttemptsWithoutUsage: 0,
  }])
  if (usage.budgetTokens !== 320 || usage.authoritative) {
    throw new Error('usage budget changed the accounting of dispatched attempts')
  }
  return { budgetTokens: usage.budgetTokens, usageOverflow: mixed.overflow }
}
