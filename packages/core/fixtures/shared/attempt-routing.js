const firstUsage = { inputTokens: 3, outputTokens: 2 }
const staleUsage = { inputTokens: 7, outputTokens: 8 }

/** Exercises audit reservations and late stream usage through the public registry. */
export async function assertAttemptRouting({ ModelAdapter, ModelRegistry, createCoreSpan }) {
  const audit = auditObserver(createCoreSpan)
  const registry = new ModelRegistry()
  registry.registerAdapter(['attempts'], new class extends ModelAdapter {
    async * stream(_request, context) {
      context.declareProviderAttemptAccounting()
      const start = () => context.startProviderAttempt({
        provider: 'attempts', model: 'fixture', method: 'POST', origin: 'https://example.invalid',
      })
      const delayed = start()
      let second
      try {
        second = await start()
        endAttempt(second)
      } finally { audit.release() }
      const first = await delayed
      if (first.attemptNumber !== 1 || second.attemptNumber !== 2) {
        throw new Error('attempt order followed checkpoints instead of reservation')
      }
      yield { type: 'usage', usage: firstUsage }
      endAttempt(first)
      yield { type: 'usage', usage: staleUsage }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const call = registry.stream({ provider: 'attempts', model: 'fixture', messages: [] },
    { observation: audit.port })
  for await (const _chunk of call) { /* drain */ }
  const report = await call.report
  assertUsage(report.attempts[0], 1, firstUsage)
  assertUsage(report.attempts[1], 2, staleUsage)
  if (report.attempts.length !== 2 || report.reported.totalTokens !== 20 || report.authoritative) {
    throw new Error('attempt usage was dropped or attributed to the wrong attempt')
  }
  return true
}

function auditObserver(createCoreSpan) {
  let release
  const gate = new Promise(resolve => { release = resolve })
  const accepted = event => ({ eventId: event.eventId, status: 'accepted', durable: true, boundary: 'local-durable' })
  return {
    release,
    port: {
      mode: 'audit',
      openSpan: createCoreSpan,
      capture: accepted,
      async checkpoint(event) {
        if (event.name === 'sdk.provider.attempt' && event.phase === 'start' && event.data.attemptNumber === 1) {
          await gate
        }
        return accepted(event)
      },
    },
  }
}

function endAttempt(attempt) {
  attempt.end({ status: 'success', dispatchState: 'sent', usageFinal: false })
}

function assertUsage(attempt, number, counters) {
  const evidence = attempt?.reported
  if (attempt?.attemptNumber !== number || attempt.coverage !== 'partial'
    || evidence?.inputTokens !== counters.inputTokens || evidence?.outputTokens !== counters.outputTokens) {
    throw new Error('streamed usage did not match the reserved attempt ordinal')
  }
}
