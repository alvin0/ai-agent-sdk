import { COMPOSITION_LIMITS } from '../common/config.ts'
import { arrayData, boundedText, capturedMethod, objectValue, ownData } from '../common/data.ts'
import { captureModelTarget } from './model-selection.ts'
import { PROVIDER_PLUGIN_API_VERSION, type ComposableModelProviderPlugin,
  type ComposableModelProviderRegistrar, type ModelProviderPluginDefinition, type ProviderMetadata } from './types.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { ModelProviderRegistrar } from '../../plugin/provider-plugin.ts'

const definitions = new WeakMap<object, ProviderMetadata>()

export function knownDefinition(value: object) { return definitions.get(value) }

function authorize(registrar: ModelProviderRegistrar, claims: readonly string[]): ComposableModelProviderRegistrar {
  const logger = Reflect.get(registrar, 'logger') as ComposableModelProviderRegistrar['logger']
  if (logger === undefined || typeof logger.child !== 'function' || typeof logger.info !== 'function'
    || typeof logger.error !== 'function') {
    throw new TypeError('Composable provider setup requires a runtime-bound logger')
  }
  return Object.freeze<ComposableModelProviderRegistrar>({
    logger,
    registerAdapter: (adapter, routes = claims) => registrar.registerAdapter(routes, adapter),
    use: middleware => registrar.use(middleware),
  })
}

function target(source: object, routes: readonly string[]) {
  compositionPolicy('definitionRoutes', routes)
  const value = ownData(source, 'defaultModel', false)
  if (value === undefined) return undefined
  const model = captureModelTarget(value, false)
  compositionPolicy('definitionTarget', { routes, provider: model.provider })
  return model
}

export function defineModelProviderPlugin(definition: ModelProviderPluginDefinition): ComposableModelProviderPlugin {
  const source = objectValue(definition)
  const { identityBytes, displayNameBytes, routesPerProvider } = COMPOSITION_LIMITS
  const id = boundedText(ownData(source, 'id'), identityBytes)
  const displayName = boundedText(ownData(source, 'displayName'), displayNameBytes)
  const family = ownData(source, 'family', false)
  const extra = family === undefined ? {} : { family: boundedText(family, identityBytes) }
  const claims = arrayData(ownData(source, 'routes'), routesPerProvider)
  const routes = Object.freeze(claims.map(route => boundedText(route, identityBytes)))
  const defaultModel = target(source, routes)
  const defaults = defaultModel === undefined ? {} : { defaultModel }
  const method: ModelProviderPluginDefinition['setup'] = capturedMethod(source, 'setup')
  function setup(registrar: ModelProviderRegistrar) {
    const cleanup = method(authorize(registrar, routes))
    return typeof cleanup === 'function' ? () => { cleanup() } : cleanup
  }
  const plugin = Object.freeze<ComposableModelProviderPlugin>({
    kind: 'model-provider-plugin', apiVersion: PROVIDER_PLUGIN_API_VERSION,
    id, displayName, routes, ...extra, ...defaults, setup,
  })
  definitions.set(plugin, Object.freeze({ id, displayName, family: extra.family ?? id, routes, ...defaults }))
  return plugin
}
