import { EmbeddingError } from '../../embedding/errors.ts'
import type { EmbeddingBatchRequest } from '../../embedding/request.ts'
import { normalizeModelFailure, type ModelFailure } from '../../errors/failure.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { OperationStatus } from '../../observation/event.ts'
import type { ModelInvocationContext } from '../../observation/report.ts'
import { type Call, Channel, type Effect, type Fault, type Send, words } from './call-packet.ts'
import type { Results } from './call-results.ts'
import { observeEmbeddingContext } from './vector-projection.ts'

export function terminal(error: unknown) {
  return compositionPolicy<OperationStatus>('embeddingTerminalStatus', normalizeModelFailure(error).code)
}

export function exception(call: Call, fault: Fault, cause?: unknown) {
  const { message, code, options, kind } = fault
  if (kind === 'configuration') return new EmbeddingError(message, code)
  const { prepared, fixed } = call
  const { provider, model } = kind === 'request'
    ? { provider: prepared.model.provider, model: prepared.model.id } : fixed
  return new EmbeddingError(message, code, {
    provider, model, ...options,
    ...kind === 'wait' ? { cause } : {},
    ...kind === 'aborted' || code === 'EMBEDDING_SPACE_INCOMPATIBLE' ? { space: prepared.spaceId } : {},
  })
}

export function providerError(value: unknown, failure: ModelFailure, request: EmbeddingBatchRequest) {
  if (value instanceof EmbeddingError) return value
  const { status, providerRetryAfterMs, requestId } = failure
  return new EmbeddingError(failure.message, failure.code, {
    cause: value,
    ...status === undefined ? {} : { status },
    ...providerRetryAfterMs === undefined ? {} : { providerRetryAfterMs },
    ...requestId === undefined ? {} : { requestId },
    provider: request.provider, model: request.model, itemIndexes: request.items.map(item => item.index),
  })
}

export function wait(delay: number, signal?: AbortSignal): Promise<boolean> {
  if (signal?.aborted) return Promise.resolve(false)
  return new Promise(resolve => {
    const abort = () => { clearTimeout(timer); resolve(false) }
    const timer = setTimeout(() => { signal?.removeEventListener('abort', abort); resolve(true) }, delay)
    signal?.addEventListener('abort', abort, { once: true })
  })
}

function observe(context: ModelInvocationContext | undefined) {
  const start = context?.startProviderAttempt
  if (context === undefined || start === undefined) return context
  return observeEmbeddingContext(context, start, () => {})
}

interface Attempt {
  ticket: Send
  request: EmbeddingBatchRequest
  context: ModelInvocationContext | undefined
}

async function failed(port: Channel, attempt: Attempt, cause: unknown) {
  const { flow, packed, call } = port
  const { ticket: { id }, request, context } = attempt
  const failure = normalizeModelFailure(cause)
  const error = providerError(cause, failure, request)
  const row = Float64Array.of(failure.providerRetryAfterMs ?? NaN, Number(call.signal.aborted))
  let effect = port.receive(flow.failed(id, failure.code, words(packed, row)))
  if ('draw' in effect) effect = port.receive(flow.drawn(id, Math.random()))
  if ('wait' in effect) {
    const { delay, next } = effect.wait
    context?.recordProviderRetry?.({ nextAttemptNumber: next, delayMs: delay, failureCode: failure.code })
    const now = performance.now()
    const completed = await wait(delay, call.signal)
    effect = port.receive(flow.waited(id, performance.now() - now, !completed))
  }
  return { effect, cause, error }
}

async function dispatch(port: Channel, attempt: Attempt) {
  const { prepared } = port.call
  for (;;) {
    const context = observe(attempt.context)
    try {
      const result = await prepared.embedBatch(attempt.request, context)
      return { result }
    } catch (cause) {
      const reply = await failed(port, attempt, cause)
      if (!('send' in reply.effect)) return reply
      // A completed timer and the continuation that enters the adapter are distinct boundaries.
      if (port.call.signal.aborted) {
        return { ...reply, effect: port.receive(port.flow.skip(reply.effect.send.id)) }
      }
    }
  }
}

function ended(port: Channel, effect: Effect, failure?: { error: EmbeddingError; cause: unknown }) {
  if ('fault' in effect) throw exception(port.call, effect.fault)
  if (!('end' in effect)) throw new Error('Unexpected embedding settlement')
  if (!effect.error) return
  return effect.error.kind === 'provider' ? failure!.error : exception(port.call, effect.error, failure?.cause)
}

async function settle(port: Channel, attempt: Attempt, results: Results) {
  try {
    const reply = await dispatch(port, attempt)
    if ('effect' in reply) return ended(port, reply.effect, reply)
    const { effect, rows } = results.sent(attempt.ticket, reply.result)
    return ended(port, 'write' in effect ? await results.write(effect.write, rows) : effect)
  } catch (error) {
    port.receive(port.flow.fault(attempt.ticket.id))
    throw error
  }
}

export async function runBatch(port: Channel, ticket: Send, results: Results) {
  const { fixed, purpose, signal, items, dimensions, observation } = port.call
  const width = dimensions === undefined ? {} : { dimensions }
  const request = {
    provider: fixed.provider, model: fixed.model, purpose, items: ticket.indexes.map(index => items[index]!),
    ...width, truncation: fixed.truncation, signal,
  }
  let batch
  try {
    batch = observation.beginBatch({
      batchIndex: ticket.id, itemCount: ticket.indexes.length, byteCount: ticket.bytes,
      estimatedTokens: Number(ticket.tokens), ...width,
    })
  } catch (error) {
    port.receive(port.flow.fault(ticket.id))
    throw error
  }
  try {
    const error = await settle(port, { ticket, request, context: batch.context ?? observation.context }, results)
    if (error) throw error
    batch.end('success')
  } catch (error) {
    try { batch.end(terminal(error), error) } catch { /* Preserve the provider error. */ }
    throw error
  }
}
