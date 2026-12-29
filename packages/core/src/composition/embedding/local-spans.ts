import { requireCompositionRuntime } from '../../internal/rust-host/composition.ts'
import { isInactiveObservationPort } from '../../internal/rust-host/inactive-observation.ts'
import { localObservationWriter } from '../../internal/rust-host/local-observation.ts'
import { flatRecord } from '../../internal/rust-host/plain.ts'
import { entropyRow } from '../../internal/rust-host/platform-effects.ts'
import { createObservationRunScope, type CorrelationContext } from '../../observation/context.ts'
import type { ObservationEvent, ObservationResource } from '../../observation/event.ts'
import type { ObservationPort } from '../../observation/port.ts'
import type { ModelInvocationContext, ProviderAttemptHandle } from '../../observation/report.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
import { safeEmbeddingFailure } from './observation-channel.ts'
import type { EmbeddingBatchObservation, EmbeddingCallObservation, EmbeddingCallObservationFacts,
  EmbeddingObservationDependencies } from './observation-types.ts'
import { embeddingState } from './state.ts'

type State = ReturnType<typeof embeddingState>
type Writer = NonNullable<ReturnType<typeof localObservationWriter>>
type Span = [number, CorrelationContext]
type Event = Omit<ObservationEvent, 'resource'>
interface Local {
  state: State
  writer: Writer
  port: ObservationPort
  resource: ObservationResource
  hooks: object
}

function publish(port: ObservationPort, resource: ObservationResource, event: Event) {
  port.capture(deepFreeze({ ...event, resource }))
}

function openQueue(port: ObservationPort, resource: ObservationResource, hooks: object) {
  if (!isInactiveObservationPort(port) || 'attributes' in resource || !flatRecord(resource, 'reported')) return
  const state = embeddingState()
  const writer = localObservationWriter(port, () => {
    const packet = state<string | null>('localPacket', resource)
    if (packet && !writer!.publish(packet)) {
      for (const event of JSON.parse(packet) as Event[]) publish(port, resource, event)
    }
  })
  return writer && { state, port, resource, writer, hooks }
}

// A diagnostic read or another producer can synchronously flush our pending events.
// Reserve in event order and let the Rust span list supply correlations and terminal fields.
function localCall(local: Local, facts: EmbeddingCallObservationFacts, attempts: State): EmbeddingCallObservation {
  const { state, port, writer, resource, hooks } = local
  const scope = createObservationRunScope()
  function sample() {
    return { time: scope.monotonicMs(), eventDraw: entropyRow(16), sequence: scope.nextSequence(),
      occurredAt: new Date().toISOString(), monotonicMs: scope.monotonicMs() }
  }
  function view(correlation: CorrelationContext): ModelInvocationContext {
    const context = { observation: port, resource, correlation: Object.freeze(correlation), scope }
    return Object.freeze<ModelInvocationContext>({
      ...context,
      startProviderAttempt(input) {
        return requireCompositionRuntime().coreJsGlue('compositionEmbeddingObservation',
          [input, { context }, attempts, hooks, correlation]) as Promise<ProviderAttemptHandle>
      },
    })
  }
  function end(slot: number) {
    let ended = false
    return (terminal: object, error: unknown) => {
      if (ended) return
      ended = true
      writer.reserve()
      const record = { slot, ...sample(), terminal: { ...terminal,
        ...error === undefined ? {} : { error: safeEmbeddingFailure(error) } } }
      const event = state<Event | null>('localSpanEnd', record)
      if (event) {
        writer.release()
        publish(port, resource, event)
      }
    }
  }
  writer.reserve()
  const [slot, parent] = state<Span>('localCallStart', {
    facts, runDraw: entropyRow(16), callDraw: entropyRow(16), traceDraw: entropyRow(16), spanDraw: entropyRow(8),
    ...sample(),
  })
  const finish = end(slot)
  return Object.freeze<EmbeddingCallObservation>({
    context: view(parent),
    beginBatch(facts) {
      writer.reserve()
      const [slot, correlation] = state<Span>('localBatchStart', {
        parent, facts, spanDraw: entropyRow(8), ...sample(),
      })
      const close = end(slot)
      return Object.freeze<EmbeddingBatchObservation>({
        context: view(correlation), end(status, error) { close({ status }, error) },
      })
    },
    end({ error, ...terminal }) { finish(terminal, error); writer.release() },
  })
}

export function bindObservation(facts: EmbeddingCallObservationFacts, deps: EmbeddingObservationDependencies,
  state: State, hooks: object): EmbeddingCallObservation {
  const context = deps.context
  const runtime = requireCompositionRuntime()
  if (context) {
    const supplied = { context, get observation() { return deps.observation }, get resource() { return deps.resource } }
    return runtime.coreJsGlue('compositionEmbeddingObservation',
      [facts, supplied, state, hooks]) as EmbeddingCallObservation
  }
  const { observation, resource } = deps
  if (observation && resource && flatRecord(facts, 'reported')) {
    const local = openQueue(observation, resource, hooks)
    if (local) return localCall(local, facts, state)
  }
  return runtime.coreJsGlue('compositionEmbeddingObservation',
    [facts, { context, observation, resource }, state, hooks]) as EmbeddingCallObservation
}
