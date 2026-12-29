import type { CallConfig } from "../../contract/call-config.ts"
import type { GenerateOptions } from "../../contract/generate-options.ts"
import type { ModelInvocationContext, ObservationPort, ObservationResource } from "../../observation/index.ts"
import { prepareRegistryCall } from "../../runtime/registry-call.ts"
import { normalizeResolvedModelInfo } from "../../runtime/model-metadata.ts"
import type { PreparedDispatch, RuntimeAdapterRegistration } from "../../runtime/model-stream.ts"
import { registrationRetry } from "../../runtime/registry-support.ts"
import type { RegistryState } from "./run-engine-registry.ts"
import { bindModelCall } from "./run-model-io.ts"

type State = RegistryState & { observation?: ObservationPort; observationResource: ObservationResource }

export async function resolveRegisteredModel(provider: string, model: string, signal: AbortSignal | undefined,
  value: unknown) {
  const state = value as State
  const registration = state.routes.registration(provider)
  const resolved = await registration.adapter.resolveModel(provider, model, signal)
  return normalizeResolvedModelInfo(registration.provider.id, model, resolved,
    { maxBytes: state.maxCatalogBytes, defaults: state.defaults })
}

export function prepareRegisteredModel(config: CallConfig, signal: AbortSignal | undefined,
  invocation: ModelInvocationContext | undefined, value: unknown) {
  const state = value as State
  return prepareRegistryCall(config, signal, invocation, {
    maxCatalogBytes: state.maxCatalogBytes,
    defaults: state.defaults,
    registration: provider => state.routes.registration(provider),
    dispatch: (options, context, prepared) => dispatch(state, options, context, prepared),
  })
}

function evidence(registration?: RuntimeAdapterRegistration) {
  if (!registration) return {}
  return {
    ...registration.family !== undefined && { providerFamily: registration.family },
    ...registration.pluginId !== undefined && { providerPluginId: registration.pluginId },
    isRetryable: (code: string) => registrationRetry(registration, code),
  }
}

function dispatch(registry: State, options: GenerateOptions, context?: ModelInvocationContext,
  prepared?: PreparedDispatch) {
  const registration = prepared?.registration ?? registry.routes.find(options.provider)
  return bindModelCall({
    options, ...evidence(registration), ...context !== undefined && { context },
    ...registry.observation !== undefined && { defaultObservation: registry.observation },
    resource: registry.observationResource,
    routePresent: prepared !== undefined || registry.routes.has(options.provider),
    registry, prepared,
  })
}

export function streamRegisteredModel(options: GenerateOptions, context: ModelInvocationContext | undefined,
  value: unknown) {
  return dispatch(value as State, options, context)
}
