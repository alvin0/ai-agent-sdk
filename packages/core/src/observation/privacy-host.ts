import { observationPolicy, requireObservationRuntime } from '../internal/rust-host/observation.ts'
import { observationTree } from '../internal/rust-host/plain.ts'
import { type ObservationEvent, safeErrorRecord } from './event.ts'
import type { ObservationContentPolicy, ContentRedactor } from './telemetry-types.ts'

type Content = 'none' | 'metadata'
type Options = { content: ObservationContentPolicy; redactors: readonly ContentRedactor[]; includeErrorStacks: boolean }
type State = { stable: WeakMap<ObservationEvent, Content>; stringify: typeof JSON.stringify }
type Prepared = { event: ObservationEvent; stable: boolean }

function defaultSerializer(state: State) {
  return JSON.stringify === state.stringify && !('toJSON' in Object.prototype) && !('toJSON' in Array.prototype)
}

// The portable sanitizer returns a detached JSON tree, with no host callbacks or live objects.
function freezeTree(value: unknown, dictionary = false) {
  if (value === null || typeof value !== 'object') return
  if (dictionary && !Array.isArray(value)) Object.setPrototypeOf(value, null)
  for (const child of Object.values(value)) freezeTree(child, dictionary)
  Object.freeze(value)
}

function publish(action: string, result: unknown, state: State, content: Content) {
  if (action === 'sanitizeData') {
    freezeTree(result)
    return result
  }
  const prepared = action === 'sanitizeDeliveryEvent' ? result as Prepared : undefined
  const event = prepared ? prepared.event : result as ObservationEvent
  freezeTree(event.correlation, true)
  freezeTree(event.data)
  Object.freeze(event.resource)
  if (prepared?.stable) state.stable.set(event, content)
  return Object.freeze(event)
}

function sanitize(
  operation: string, source: unknown, options: Options, state: State,
) {
  const { content, redactors } = options
  const count = redactors.length
  if (!count && defaultSerializer(state) && observationTree(source)) {
    const reply = observationPolicy<{ value: unknown } | null>('privacyPacket', { operation, source, content })
    if (reply) return publish(operation, reply.value, state, content as Content)
  }
  // Accessors, errors, redactors and unusual Date or serialization hooks have observable
  // interleaving with the privacy walk. Keep those identities live only for the duration of this call.
  const result = requireObservationRuntime().coreJsGlue('observationPrivacy',
    [operation, source, options, content, safeErrorRecord, redactors, count])
  return publish(operation, result, state, content as Content)
}

export function privacy<T>(operation: string, source: unknown, options: Options | Content | undefined,
  state: State): T {
  if (operation === 'usesDefaultSerializer') return defaultSerializer(state) as T
  if (operation === 'stableDelivery') {
    return (state.stable.get(source as ObservationEvent) === options && defaultSerializer(state)) as T
  }
  if (operation === 'serializedBytes') return observationPolicy<T>('serializedBytes', JSON.stringify(source))
  return sanitize(operation, source, options as Options, state) as T
}
