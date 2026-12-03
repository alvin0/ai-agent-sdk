import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { COMPOSITION_LIMITS, MODEL_BINDING_ERROR_CODES } from '../common/config.ts'
import { boundedText, objectValue, ownData } from '../common/data.ts'
import type { ModelTarget, ProviderSelection, RuntimeProviderInfo } from './types.ts'

export function captureModelTarget(value: unknown, allowRouteOnly: false): ModelTarget
export function captureModelTarget(value: unknown,
  allowRouteOnly: true): { readonly provider: string; readonly id?: string }
export function captureModelTarget(value: unknown, allowRouteOnly: boolean) {
  const input = objectValue(value)
  if (Reflect.ownKeys(input).some(key => key !== 'provider' && key !== 'id')) {
    throw new TypeError('Model target contains unsupported fields')
  }
  const provider = boundedText(ownData(input, 'provider'), COMPOSITION_LIMITS.identityBytes)
  const descriptor = Object.getOwnPropertyDescriptor(input, 'id')
  if (descriptor !== undefined && !('value' in descriptor)) throw new TypeError('Model ID must be data')
  const id = descriptor === undefined && allowRouteOnly
    ? undefined : boundedText(descriptor?.value, COMPOSITION_LIMITS.modelIdBytes)
  return Object.freeze({ provider, ...(id === undefined ? {} : { id }) })
}

/** Configured routes, in registration order, for a diagnostic that names the real choices. */
function routeList(selection: ProviderSelection): string {
  const routes = selection.providers.flatMap(provider => provider.routes)
  return routes.length === 0 ? '<none>' : routes.map(route => JSON.stringify(route)).join(', ')
}

type RouteTarget = { readonly provider: string; readonly id?: string }

function unknownRoute(selection: ProviderSelection, route: string): never {
  throw new AgentSdkError(
    `Agent model route ${JSON.stringify(route)} is unavailable; configured routes: ${routeList(selection)}`,
    MODEL_BINDING_ERROR_CODES.UNKNOWN_ROUTE,
  )
}

function missingDefault(selection: ProviderSelection, route: string | undefined): never {
  const message = route === undefined
    ? 'Agent model requires an explicit target or default; give the agent { provider, id } '
      + `or set defaultModel on one of the configured routes: ${routeList(selection)}`
    : `Route ${JSON.stringify(route)} has no configured model default; give the agent a full target `
      + `{ provider: ${JSON.stringify(route)}, id: '<model-id>' } or set defaultModel on that route`
  throw new AgentSdkError(message, MODEL_BINDING_ERROR_CODES.MISSING_DEFAULT)
}

function ambiguousDefault(selection: ProviderSelection): never {
  const routes = selection.providers.flatMap(provider => provider.defaultModel === undefined
    ? [] : [JSON.stringify(provider.defaultModel.provider)])
  throw new AgentSdkError(
    `Agent model defaults are ambiguous: ${routes.join(', ')} `
    + 'each configure a defaultModel. Resolve it explicitly: set `defaultProvider` on the runtime '
    + 'options to pick one route, or give the agent a { provider, id } model target',
    MODEL_BINDING_ERROR_CODES.AMBIGUOUS_DEFAULT,
  )
}

function resolveModelInTypeScript(selection: ProviderSelection, route: string | undefined,
  target: RouteTarget | undefined): ModelTarget {
  if (route !== undefined) {
    const owner = selection.providers.find(provider => provider.routes.includes(route))
    if (owner === undefined) return unknownRoute(selection, route)
    if (target?.id !== undefined) return Object.freeze({ provider: route, id: target.id })
    if (owner.defaultModel?.provider === route) return Object.freeze({ ...owner.defaultModel })
    return missingDefault(selection, route)
  }
  const defaults = selection.providers.flatMap(provider =>
    provider.defaultModel === undefined ? [] : [provider.defaultModel])
  if (defaults.length === 0) return missingDefault(selection, route)
  if (defaults.length !== 1) return ambiguousDefault(selection)
  return Object.freeze({ ...defaults[0]! })
}

const UNKNOWN_ROUTE = 0xffff_ffff
interface CapturedModelIndex {
  readonly routeTokens: ReadonlyMap<string, number>
  readonly words: Uint32Array
}
const capturedIndexes = new WeakMap<ProviderSelection, CapturedModelIndex>()

/** Only captured, frozen provider declarations enter this index. Keep route
 * strings and model objects on the host so they never undergo UTF-8 conversion. */
function modelIndex(selection: ProviderSelection): CapturedModelIndex {
  const captured = capturedIndexes.get(selection)
  if (captured !== undefined) return captured
  const routeTokens = new Map<string, number>()
  const owners: number[] = []
  for (const [index, provider] of selection.providers.entries()) {
    for (const route of provider.routes) {
      owners.push(index + 1)
      routeTokens.set(route, owners.length)
    }
  }
  const defaultRoute = selection.defaultProvider === undefined
    ? 0 : routeTokens.get(selection.defaultProvider) ?? UNKNOWN_ROUTE
  const defaults = selection.providers.map(provider => provider.defaultModel === undefined
    ? 0 : routeTokens.get(provider.defaultModel.provider) ?? UNKNOWN_ROUTE)
  const words = Uint32Array.of(owners.length, defaultRoute, ...owners, ...defaults)
  const result = { routeTokens, words }
  capturedIndexes.set(selection, result)
  return result
}

function selectedModel(decision: number, selection: ProviderSelection, route: string | undefined,
  target: RouteTarget | undefined): ModelTarget {
  if (decision === 0) return unknownRoute(selection, route!)
  if (decision === 1) return missingDefault(selection, route)
  if (decision === 2) return ambiguousDefault(selection)
  if (decision === 3) return Object.freeze({ provider: target!.provider, id: target!.id! })
  return Object.freeze({ ...selection.providers[decision - 4]!.defaultModel! })
}

/** No discovery or error-time failover: only explicit targets and captured omission defaults. */
export function resolveAgentModel(selection: ProviderSelection, input?: unknown): ModelTarget {
  let target: RouteTarget | undefined
  try { target = input === undefined ? undefined : captureModelTarget(input, true) }
  catch { throw new AgentSdkError('Agent model target is invalid', MODEL_BINDING_ERROR_CODES.INVALID) }
  const route = target?.provider ?? selection.defaultProvider
  const runtime = getRustRuntime()
  if (runtime === undefined) return resolveModelInTypeScript(selection, route, target)
  const index = modelIndex(selection)
  const explicitRoute = target === undefined ? 0 : index.routeTokens.get(target.provider) ?? UNKNOWN_ROUTE
  return selectedModel(runtime.selectRegistryModel(index.words, explicitRoute, target?.id !== undefined),
    selection, route, target)
}

export function providerTopology(selection: ProviderSelection): readonly RuntimeProviderInfo[] {
  return Object.freeze(selection.providers.flatMap(provider => provider.routes.map(route => Object.freeze({
    id: route, route, name: provider.displayName, pluginId: provider.id, family: provider.family,
    ...(provider.defaultModel?.provider === route ? { defaultModel: Object.freeze({ ...provider.defaultModel }) } : {}),
  }))))
}
