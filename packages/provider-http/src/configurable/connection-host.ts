import { attributionHeaders, type ModelInvocationContext, type ResolvedRetryPolicy } from '@alvin0/ai-agent-sdk-core'
import type { HttpConnection, ProviderCatalogModel } from '../base/http-types.ts'
import { markCapturedConnection } from '../transport/connection.ts'
import { requireProviderHttpRuntime } from '../transport/bridge.ts'
import { configuredHeaderLayers, DEFAULT_TRANSPORT_HEADERS, mergeHeaderLayers,
  type HeaderLayerInput } from '../transport/header-layers.ts'
import { DEFAULT_REQUEST_TIMEOUT_MS, positiveFinite, type ResolvedTransportLimits } from '../transport/limits.ts'
import { operation as run } from '../transport/operation.ts'
import { keepLimits, type Plan } from '../transport/bounds.ts'
import { policy } from '../transport/policy.ts'
import { raceWithSignal } from '../transport/http-race.ts'
import { authEffects, authSchemeResolved } from './auth.ts'
import type { HttpCatalog } from './catalog.ts'
import type { AuthScheme, HttpProviderOptions, ResolvedAuth } from './http-options.ts'

interface ConnectionHost<Dialect extends object> {
  readonly options: HttpProviderOptions<Dialect>
  readonly dialect: Dialect
  readonly retry: ResolvedRetryPolicy
  readonly catalogCache: HttpCatalog<Dialect>
  readonly catalogHooks?: object
  readonly displayName: string
}
interface ConnectionOperation {
  signal: AbortSignal | undefined; context: ModelInvocationContext | undefined; model: string | undefined
}

type Options = HttpProviderOptions<object>
type Invocation = ConnectionOperation & { signal: AbortSignal }
type Fields = Partial<HttpConnection> & Pick<HttpConnection, 'streamIdleTimeoutMs' | 'maxErrorBodyBytes'>
type Prepared = {
  baseUrl: string; timeout: number; fields?: Fields; emptyCatalog?: boolean; limits?: Plan
}
const prepared = new WeakMap<object, Prepared>()

/** Install only the projection of an immutable SDK snapshot, without credentials or callbacks. */
export function planConnection(options: Options, fields: object) {
  const plan = policy<(Prepared & { fields: Fields; transport: ResolvedTransportLimits }) | null>('connectionPlan', {
    fields, discovery: options.discoverModels !== undefined, timeout: DEFAULT_REQUEST_TIMEOUT_MS,
  })
  if (plan) {
    const { fields, transport, ...state } = plan
    prepared.set(options, { ...state, fields, limits: { fields, transport, keys: Object.keys(transport) } })
  }
}

function prepare(options: Options) {
  const previous = prepared.get(options)
  if (previous) return previous
  const timeout = positiveFinite(options.requestTimeoutMs ?? DEFAULT_REQUEST_TIMEOUT_MS, 'requestTimeoutMs')
  const baseUrl = policy<string>('normalizeBase', [options.baseUrl])
  const value: Prepared = { baseUrl, timeout }
  prepared.set(options, value)
  return value
}

function fields(options: Options, state: Prepared) {
  state.fields ??= policy<Fields>('connectionOptions', [{
    streamIdleTimeoutMs: options.streamIdleTimeoutMs, requestTimeoutMs: options.requestTimeoutMs,
    maxRequestBytes: options.maxRequestBytes, maxResponseBytes: options.maxResponseBytes,
    maxResponseChunks: options.maxResponseChunks, maxSseEvents: options.maxSseEvents,
    maxSseEventChars: options.maxSseEventChars, maxErrorBodyBytes: options.maxErrorBodyBytes,
    allowInsecureHttp: options.allowInsecureHttp, requestLoggerTimeoutMs: options.requestLoggerTimeoutMs,
    defaultMaxTokens: options.defaultMaxTokens, defaultContextWindow: options.defaultContextWindow,
  }])
  return state.fields
}

function capture(host: ConnectionHost<object>, provider: string, invocation: Invocation) {
  const { options } = host
  const { context, model, signal } = invocation
  const extra = typeof options.headers === 'function'
    ? options.headers({ provider, ...(context?.agentId === undefined ? {} : { agentId: context.agentId }), signal })
    : options.headers
  const entry = model === undefined ? undefined : options.models?.find(candidate => candidate.id === model)
  const sources = {
    transport: () => options.baseHeaders ?? DEFAULT_TRANSPORT_HEADERS,
    attribution: () => attributionHeaders(),
    protocol: () => options.protocol.protocolHeaders?.(host.dialect),
    route: () => extra,
    model: () => entry?.headers,
    agent: () => context?.providerOptions?.headers,
  }
  return configuredHeaderLayers(() => undefined, (key, layer) => ({
    layer, headers: sources[key as keyof typeof sources]() ?? {},
  }))
}

function ownData(values: Readonly<Record<string, string>>) {
  return Object.fromEntries(Object.entries(values).filter(([key]) => key !== '__proto__'))
}

function discover(host: ConnectionHost<object>, provider: string, invocation: Invocation,
  connection: Pick<HttpConnection, 'baseUrl' | 'headers'>) {
  const options = { signal: invocation.signal, context: invocation.context }
  const args = [provider, connection.baseUrl!, connection.headers!, options] as const
  if (!host.catalogHooks) return host.catalogCache.resolve(...args)
  return requireProviderHttpRuntime().glue('catalogResolve', [host.catalogCache, args], host.catalogHooks) as
    Promise<readonly ProviderCatalogModel[]>
}

function resolveOptions(host: ConnectionHost<object>, layers: readonly HeaderLayerInput[],
  state: Prepared, auth: ResolvedAuth) {
  const query = Object.keys(auth.query)
  const merged = mergeHeaderLayers([...layers, { layer: 'auth', headers: auth.headers }])
  const { requestLoggerTimeoutMs, defaultMaxTokens, defaultContextWindow, ...bounds } = fields(host.options, state)
  return {
    baseUrl: state.baseUrl, ...merged,
    ...(query.length ? { queryOverrides: auth.query, sensitiveQueryParamNames: Object.freeze(query) } : {}),
    ...bounds,
    ...(host.options.fetch === undefined ? {} : { fetch: host.options.fetch }),
    ...(requestLoggerTimeoutMs === undefined ? {} : { requestLoggerTimeoutMs }),
    retryPolicy: host.retry, models: host.options.models,
    ...(defaultMaxTokens === undefined ? {} : { defaultMaxTokens }),
    ...(defaultContextWindow === undefined ? {} : { defaultContextWindow }),
  }
}

/** Rust admits header layers before credentials and coordinates concurrent schemes. */
export async function configuredConnection<Dialect extends object>(
  target: ConnectionHost<Dialect>, provider: string, input: ConnectionOperation,
): Promise<HttpConnection> {
  const host = target as unknown as ConnectionHost<object>
  const { signal, context, model } = input
  const state = prepare(host.options)
  const deadline = AbortSignal.timeout(state.timeout)
  const bounded = signal === undefined ? deadline : AbortSignal.any([signal, deadline])
  const invocation = { signal: bounded, context, model }
  const layers = capture(host, provider, invocation)
  let output: ReturnType<typeof resolveOptions>
  const collect = (auth: ResolvedAuth) => {
    output = resolveOptions(host, layers, state, auth)
    return output.models != null
  }
  const models = async () => {
    output.models = await (state.emptyCatalog && host.options.discoverModels === undefined
      ? [] : discover(host, provider, invocation, output))
  }
  const schemes = host.options.auth
  if (Array.isArray(schemes) && schemes.length !== 1) {
    const effects = authEffects(host, provider, bounded, context)
    await run<Promise<void>>('configuredConnection', {
      scheme: effects.scheme,
      mergeAuth: ids => collect(effects.collect(ids as number[])), models,
    }, { signal: bounded }, { count: effects.count })
  } else {
    const scheme = (Array.isArray(schemes) ? schemes[0] : schemes) as AuthScheme
    const pending = authSchemeResolved(host, scheme, provider, { signal: bounded, context })
    const auth = await raceWithSignal(pending, bounded)
    if (!collect({ headers: ownData(auth.headers), query: ownData(auth.query) })) await models()
  }
  const connection = markCapturedConnection(output! as HttpConnection)
  if (state.limits) keepLimits(connection, state.limits)
  return connection
}
