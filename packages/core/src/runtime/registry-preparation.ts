import { callConfigEquals, type CallConfig, type CallConfigAdapterDefaults } from '../contract/call-config.ts'
import type { ModelInvocationContext } from '../observation/report.ts'
import { ModelError } from '../errors/model-error.ts'
import { deepFreeze } from '../primitives/freeze.ts'
import { normalizeResolvedModelInfo, resolveCallWithModelInfo } from './model-metadata.ts'
import type { PreparedCall, prepareRegistryCall } from './registry-call.ts'
import { modelRuntimePolicy } from './require-runtime.ts'

function adapterDefaults(source: CallConfig, resolved: CallConfig): CallConfigAdapterDefaults {
  const explicit = source.maxTokens !== undefined
  const facts = { explicit, resolved: !explicit && resolved.maxTokens !== undefined }
  const supplied = modelRuntimePolicy<boolean>('preparedDefault', facts)
  return deepFreeze<CallConfigAdapterDefaults>(supplied ? { maxTokens: true } : {})
}

/** Keep the registration, opaque adapter call and original signal on this side of the boundary. */
export async function prepareBoundCall(config: CallConfig, signal: AbortSignal | undefined,
  invocation: ModelInvocationContext | undefined,
  host: Parameters<typeof prepareRegistryCall>[3]): Promise<PreparedCall> {
  const registration = host.registration(config.provider)
  const call = await registration.adapter.prepareCall(config.provider, config.model, signal, invocation)
  const modelInfo = normalizeResolvedModelInfo(registration.provider.id, config.model, call.model,
    { maxBytes: host.maxCatalogBytes, defaults: host.defaults })
  const resolved = resolveCallWithModelInfo(config, modelInfo, host.defaults)
  const snapshot = deepFreeze(structuredClone(resolved.config))
  const context = resolved.context === undefined ? undefined : deepFreeze(structuredClone(resolved.context))
  const defaults = adapterDefaults(config, snapshot)
  const model = deepFreeze(structuredClone(modelInfo))
  let used = false
  const stream: PreparedCall['stream'] = (options, active = invocation) => {
    modelRuntimePolicy('dispatchPrepared', used, () => callConfigEquals(options, snapshot),
      error => new ModelError(error.message, error.code!))
    used = true
    return host.dispatch(options, active, {
      registration, config: snapshot, modelInfo,
      dispatch: (request, current) => call.stream(request, current),
    })
  }
  return Object.freeze({
    config: snapshot, model, retryPolicy: registration.retryPolicy, adapterDefaults: defaults,
    ...context === undefined ? {} : { context },
    ...resolved.inputModalities === undefined ? {} : { inputModalities: Object.freeze([...resolved.inputModalities]) },
    stream,
  })
}
