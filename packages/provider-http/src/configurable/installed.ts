import { AgentSdkError, attributionHeaders } from '@alvin0/ai-agent-sdk-core'
import { captureHeaderLayer, DEFAULT_TRANSPORT_HEADERS } from '../common/header-layers.ts'
import { observeCredentialOperation } from '../observation/operations.ts'
import { requireProviderHttpRuntime } from '../transport/bridge.ts'
import { markCapturedConnection } from '../transport/connection.ts'
import { DEFAULT_REQUEST_TIMEOUT_MS, positiveFinite } from '../transport/limits.ts'
import { raceWithSignal } from '../transport/http-race.ts'
import type { HttpConnection } from '../base/http-types.ts'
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

export function snapshotConfiguration(options: Options): Options {
  if (!projections.has(options)) return snapshot(options)
  const { auth, models, baseUrl, baseHeaders = DEFAULT_TRANSPORT_HEADERS } = options
  if (!Array.isArray(models) || Array.isArray(auth) || !('kind' in auth) || auth.kind !== 'dynamic' ||
    typeof baseUrl !== 'string' || options.headers !== undefined || options.query !== undefined ||
    options.body !== undefined || 'toJSON' in Object.prototype || 'toJSON' in Array.prototype) return snapshot(options)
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
  for (const value of Object.values(fields)) {
    if (value !== undefined && value !== baseUrl && typeof value !== 'boolean' &&
      (!Number.isFinite(value) || Object.is(value, -0))) return snapshot(options)
  }
  const packet = JSON.stringify({ fields, length: models.length, bytes: encoder.encode(JSON.stringify(models)).length,
    transport: Object.keys(baseHeaders) })
  const plan = requireProviderHttpRuntime().glue('configuredPlan', [packet], {}) as [string, Admit] | undefined
  if (!plan) return snapshot(options)
  const [settings, admit] = plan
  const captured = Object.freeze({ ...options, ...JSON.parse(settings) as Partial<Options>, auth: Object.freeze([auth]) })
  plans.set(captured, { admit, transport: Object.values(baseHeaders), scheme: auth })
  return captured
}

function checked(reply: string) {
  if (reply[0] !== '!') return reply
  const { message, code } = JSON.parse(reply.slice(1)) as { message: string; code: string }
  throw new AgentSdkError(message, code)
}

// The two admissions bracket the credential effect. The public reply stays
// local to this invocation. No header value is serialized or retained in Rust.
export async function configuredConnection(...args: Parameters<typeof connect>): Promise<HttpConnection> {
  const [host, provider, { context, signal, model }] = args
  const options = host.options
  const plan = plans.get(options)
  if (!plan || 'toJSON' in Object.prototype || 'toJSON' in Array.prototype) return connect(...args)
  const deadline = AbortSignal.timeout(positiveFinite(options.requestTimeoutMs ?? DEFAULT_REQUEST_TIMEOUT_MS, 'requestTimeoutMs'))
  const bounded = signal === undefined ? deadline : AbortSignal.any([signal, deadline])
  const entry = model === undefined ? undefined : options.models?.find(candidate => candidate.id === model)
  const values = [...plan.transport]
  const names: [string, number][] = []
  function add(layer: Layer) {
    for (const name of Object.keys(layer)) names.push([name, values.push(layer[name]!) - 1])
  }
  add(attributionHeaders())
  const protocol = options.protocol.protocolHeaders?.(host.dialect)
  if (protocol != null) add(captureHeaderLayer({ layer: 'wire-protocol', headers: protocol }).headers)
  if (entry?.headers != null) add(captureHeaderLayer({ layer: 'endpoint', headers: entry.headers }).headers)
  const agent = context?.providerOptions?.headers
  if (agent != null) add(captureHeaderLayer({ layer: 'endpoint', headers: agent }).headers)
  const prior = checked(plan.admit(JSON.stringify(names)))
  const pending = observeCredentialOperation(context, provider, 'resolve', async () =>
    await plan.scheme.resolve(bounded, context, provider))
  const auth = await raceWithSignal(pending, bounded)
  const credentials = []
  for (const [key, value] of Object.entries(auth)) {
    if (key === '__proto__') continue
    const length = typeof value === 'string' && !/[\r\n\0]/.test(value) ? value.length : null
    credentials.push([key.toLowerCase(), values.push(value) - 1, length])
  }
  const reply = checked(plan.admit(JSON.stringify(credentials), prior))
  const [bounds, slots, sensitive] = JSON.parse(reply) as [Pick<HttpConnection, 'baseUrl' | 'streamIdleTimeoutMs'>, Record<string, number>, string[]]
  const headers = Object.create(null) as Record<string, string>
  for (const key of Object.keys(slots)) headers[key] = values[slots[key]!]!
  return markCapturedConnection({ ...bounds, headers: Object.freeze(headers), sensitiveHeaderNames: Object.freeze(sensitive),
    ...(options.fetch === undefined ? {} : { fetch: options.fetch }), retryPolicy: host.retry, models: options.models! })
}
