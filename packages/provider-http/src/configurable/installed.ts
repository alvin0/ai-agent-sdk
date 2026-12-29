import { AgentSdkError, attributionHeaders, type ModelInvocationContext } from '@alvin0/ai-agent-sdk-core'
import { captureHeaderLayer, DEFAULT_TRANSPORT_HEADERS } from '../transport/header-layers.ts'
import { observeCredentialOperation } from '../observation/operations.ts'
import { requireProviderHttpRuntime } from '../transport/bridge.ts'
import { markCapturedConnection } from '../transport/connection.ts'
import { DEFAULT_REQUEST_TIMEOUT_MS, positiveFinite } from '../transport/limits.ts'
import { raceWithSignal } from '../transport/http-race.ts'
import type { HttpConnection } from '../base/http-types.ts'
import { planConnection } from './connection-host.ts'
import { configuredConnection as connect } from './connection.ts'
import { snapshotConfiguration as snapshot } from './configuration-snapshot.ts'
import type { HttpProviderOptions } from './http-options.ts'

type Options = HttpProviderOptions<object>
type Admit = (packet: string, previous?: string) => string
type Layer = Readonly<Record<string, string>>
type Plan = { admit: Admit; transport: readonly string[]; scheme: Extract<Options['auth'], { kind: 'dynamic' }> }
const projections = new WeakSet<object>()
const plans = new WeakMap<object, Plan>()
const encoder = new TextEncoder()

// Only the runtime bridge can supply a projected options record. Its JSON
// fields are already detached, bounded, recursively frozen data. Never probe
// a legacy provider's options here, even if they appear to have this shape.
export function installRuntime<T>(options: Options, create: (options: Options) => T): T {
  projections.add(options)
  try { return create(options) } finally { projections.delete(options) }
}

const customJson = () => 'toJSON' in Object.prototype || 'toJSON' in Array.prototype

/** The numbers and flags of a record that Rust can check as one packet. */
function plainFields(options: Options, baseUrl: string) {
  const fields = {
    baseUrl, maxCatalogModels: options.maxCatalogModels, maxCatalogBytes: options.maxCatalogBytes,
    catalogTtlMs: options.catalogTtlMs, catalogStaleTtlMs: options.catalogStaleTtlMs,
    catalogFailureBackoffMs: options.catalogFailureBackoffMs, streamIdleTimeoutMs: options.streamIdleTimeoutMs,
    requestTimeoutMs: options.requestTimeoutMs, maxRequestBytes: options.maxRequestBytes,
    maxResponseBytes: options.maxResponseBytes, maxResponseChunks: options.maxResponseChunks,
    maxSseEvents: options.maxSseEvents, maxSseEventChars: options.maxSseEventChars,
    maxErrorBodyBytes: options.maxErrorBodyBytes, allowInsecureHttp: options.allowInsecureHttp,
    requestLoggerTimeoutMs: options.requestLoggerTimeoutMs, defaultMaxTokens: options.defaultMaxTokens,
    defaultContextWindow: options.defaultContextWindow,
  }
  const exact = (value: unknown) => value === undefined || value === baseUrl || typeof value === 'boolean'
    || (Number.isFinite(value) && !Object.is(value, -0))
  return Object.values(fields).every(exact) ? fields : undefined
}

const staticLayers = (options: Options) => options.headers !== undefined || options.query !== undefined
  || options.body !== undefined

/** The fields of a projected record that a plan needs. Each one is read once. */
function projected(options: Options) {
  const { auth, models, baseUrl, baseHeaders = DEFAULT_TRANSPORT_HEADERS } = options
  if (!Array.isArray(models) || Array.isArray(auth) || !('kind' in auth) || auth.kind !== 'dynamic') return
  if (typeof baseUrl !== 'string' || staticLayers(options) || customJson()) return
  return { scheme: auth, models: models as readonly unknown[], baseUrl, baseHeaders }
}

export function snapshotConfiguration(options: Options): Options {
  const source = projections.has(options) ? projected(options) : undefined
  const fields = source && plainFields(options, source.baseUrl)
  if (!fields) {
    const captured = snapshot(options)
    if (projections.has(options) && !customJson()) prepareCaptured(captured)
    return captured
  }
  const { scheme, models, baseHeaders } = source
  const packet = JSON.stringify({ fields, length: models.length, bytes: encoder.encode(JSON.stringify(models)).length,
    transport: Object.keys(baseHeaders) })
  const plan = requireProviderHttpRuntime().glue('configuredPlan', [packet], {}) as [string, Admit] | undefined
  if (!plan) return snapshot(options)
  const [settings, admit] = plan
  const captured = Object.freeze({ ...options, ...JSON.parse(settings) as Partial<Options>,
    auth: Object.freeze([scheme]) })
  plans.set(captured, { admit, transport: Object.values(baseHeaders), scheme })
  return captured
}

function checked(reply: string) {
  if (reply[0] !== '!') return reply
  const { message, code } = JSON.parse(reply.slice(1)) as { message: string; code: string }
  throw new AgentSdkError(message, code)
}

function prepareCaptured(options: Options) {
  const base = options.baseUrl
  if (typeof base !== 'string' || 'discoverModels' in Object.prototype) return
  const fields = plainFields(options, base)
  if (fields && !Object.keys(fields).some(key => key in Object.prototype)) planConnection(options, fields)
}

type Connect = Parameters<typeof connect>
type State = Pick<Connect[0], 'options' | 'dialect' | 'retry'> & { catalog: Connect[0]['catalogCache'] }
type Binding = { states?: WeakMap<object, State>; catalogHooks: object }

type Inputs = [provider: string, signal?: AbortSignal | undefined,
  context?: ModelInvocationContext | undefined, model?: string | undefined]

export function connectAdapter(binding: Binding, adapter: object, ...[provider, signal, context, model]: Inputs) {
  const { options, dialect, retry, catalog } = binding.states!.get(adapter)!
  const displayName = (adapter as { displayName: string }).displayName
  const host = { options, dialect, retry, catalogCache: catalog, displayName,
    ...(options.models === undefined && { catalogHooks: binding.catalogHooks }) }
  return configuredConnection(host, provider, { signal, context, model })
}

/** Collect the public header layers in order. Only their names go to Rust. */
function publicLayers(host: Connect[0], options: Options, { context, model }: Pick<Connect[2], 'context' | 'model'>,
  values: string[]): [string, number][] {
  const names: [string, number][] = []
  const add = (layer: Layer) => {
    for (const name of Object.keys(layer)) names.push([name, values.push(layer[name]!) - 1])
  }
  const capture = (layer: 'wire-protocol' | 'endpoint', headers: Layer | null | undefined) => {
    if (headers != null) add(captureHeaderLayer({ layer, headers }).headers)
  }
  const entry = model === undefined ? undefined : options.models?.find(candidate => candidate.id === model)
  add(attributionHeaders())
  capture('wire-protocol', options.protocol.protocolHeaders?.(host.dialect))
  if (entry?.headers != null) capture('endpoint', entry.headers)
  capture('endpoint', context?.providerOptions?.headers)
  return names
}

function credentialRows(auth: Layer, values: string[]) {
  const rows = []
  for (const [key, value] of Object.entries(auth)) {
    if (key === '__proto__') continue
    const length = typeof value === 'string' && !/[\r\n\0]/.test(value) ? value.length : null
    rows.push([key.toLowerCase(), values.push(value) - 1, length])
  }
  return rows
}

// The two admissions bracket the credential effect. The public reply stays
// local to this invocation. No header value is serialized or retained in Rust.
async function configuredConnection(...args: Connect): Promise<HttpConnection> {
  const [host, provider, { context, signal, model }] = args
  const options = host.options
  const plan = plans.get(options)
  if (!plan || customJson()) return connect(...args)
  const deadline = AbortSignal.timeout(positiveFinite(options.requestTimeoutMs ?? DEFAULT_REQUEST_TIMEOUT_MS,
    'requestTimeoutMs'))
  const bounded = signal === undefined ? deadline : AbortSignal.any([signal, deadline])
  const values = [...plan.transport]
  const prior = checked(plan.admit(JSON.stringify(publicLayers(host, options, { context, model }, values))))
  const pending = observeCredentialOperation(context, provider, 'resolve', async () =>
    await plan.scheme.resolve(bounded, context, provider))
  const credentials = credentialRows(await raceWithSignal(pending, bounded), values)
  const reply = checked(plan.admit(JSON.stringify(credentials), prior))
  const [bounds, slots, sensitive] = JSON.parse(reply) as [Pick<HttpConnection, 'baseUrl' | 'streamIdleTimeoutMs'>,
    Record<string, number>, string[]]
  const headers = Object.create(null) as Record<string, string>
  for (const key of Object.keys(slots)) headers[key] = values[slots[key]!]!
  return markCapturedConnection({
    ...bounds, headers: Object.freeze(headers), sensitiveHeaderNames: Object.freeze(sensitive),
    ...(options.fetch === undefined ? {} : { fetch: options.fetch }), retryPolicy: host.retry, models: options.models!,
  })
}
