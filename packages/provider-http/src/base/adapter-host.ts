import {
  type GenerateOptions, type ModelInvocationContext, type ResolvedModelInfo, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import type {
  HttpConnection, ProviderRequest, ProviderRequestLogRecord, ProviderResponseLogRecord,
} from './http-types.ts'
import { resolveTransportLimits } from '../transport/limits.ts'
import { endpointUrl, redactQueryUrl, redactHeaders } from '../transport/http.ts'
import { adapterCodec, adapterErrorCode, configuredMethods } from '../transport/codec-marker.ts'
import { bridgeHooks, logRecord, type Callback, type LogPayload } from '../transport/bridge.ts'
import type { OpenBridge } from '../transport/bridge-types.ts'
import { captureTransportConnection } from '../transport/connection.ts'
import { catalogModelInfo, raceWithSignal } from './transport.ts'
import { isRequestLogUnread } from './request-log.ts'
import { isResponseLogUnread } from './response-log.ts'
import { TranslateBridge } from './translate-bridge.ts'
import { captureRequest, type Generation } from './request-host.ts'
import type { SseEvent } from '../stream/sse.ts'
import type { ProviderProtocolChunk } from '../stream/types.ts'

type Context = ModelInvocationContext
type ErrorCode = (status: number, detail: string) => string | undefined
type Wire = { value?: unknown; encoded?: string; passthrough?: true }
type Pending = Wire | Promise<Wire>
type Data = { value?: unknown; prepared?: Pending; rust?: object }
type Stream = (options: GenerateOptions, context?: Context) => AsyncGenerator<StreamChunk>
type Direct = { source: AsyncIterable<StreamChunk>; teardown: AbortController; label: string }
type Dispatch = OpenBridge | Direct
type Open = (options: GenerateOptions, context?: Context) => Dispatch | Promise<Dispatch>
type Api = {
  forward(open: Open, iterate: Api['iterate'], classify: (input: Dispatch, error: unknown) => unknown,
    abort: (signal: AbortController, label: string) => void): Stream
  prepared(): object
  exchange(hooks: object, config: object, pipeline: object): Direct
  direct(hooks: object): (config: object, pipeline: object, dual: boolean) => Direct
  open(args: unknown[], hooks: object): OpenBridge
  iterate(input: OpenBridge): AsyncIterable<unknown>
}

interface Adapter {
  displayName: string
  connect(provider: string, signal?: AbortSignal, context?: Context, model?: string): Promise<HttpConnection>
  modelInfoFor(connection: HttpConnection, provider: string, model: string): ResolvedModelInfo
  decorateModel(info: ResolvedModelInfo, connection: HttpConnection): ResolvedModelInfo
  baseHeaders(): Record<string, string>
  endpointPath(request: ProviderRequest): string
  buildBody(request: ProviderRequest): unknown
  [adapterCodec]?(request: ProviderRequest): unknown
  [adapterErrorCode]?(): ErrorCode | undefined
  providerErrorCode(status: number, detail: string): string
  observeRequest(record: ProviderRequestLogRecord): unknown
  observeResponse(record: ProviderResponseLogRecord): unknown
  translate(events: AsyncIterable<SseEvent>, request: ProviderRequest): AsyncIterable<ProviderProtocolChunk>
}
type Configured = {
  hooks?: { states?: WeakMap<object, { builtin: boolean; options: { protocol: { id: string } } }> }
  configuredHeaders?: Adapter['baseHeaders']
  configuredCodec?: Adapter[typeof adapterCodec]
}
const configured = configuredMethods as Configured
const serializer = Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body')

async function connect(adapter: Adapter, provider: string, signal?: AbortSignal, call?: [Context | undefined, string]) {
  const connection = call === undefined ? await adapter.connect(provider, signal)
    : await adapter.connect(provider, signal, call[0], call[1])
  const headers = adapter.baseHeaders
  if (headers === configured.configuredHeaders && headers !== undefined) return connection
  return captureTransportConnection(connection, headers.call(adapter))
}

function resolve(adapter: Adapter, connection: HttpConnection, provider: string, model: string): Generation {
  const info = adapter.modelInfoFor(connection, provider, model)
  return { connection, model: adapter.decorateModel(info, connection) }
}

function code(adapter: Adapter, base: Adapter): ErrorCode | undefined {
  if (adapter[adapterErrorCode] !== undefined) return adapter[adapterErrorCode]!()
  if (adapter.providerErrorCode === base.providerErrorCode) return undefined
  return (status, detail) => adapter.providerErrorCode(status, detail)
}

function response(adapter: Adapter, options: GenerateOptions, value: LogPayload) {
  value.model = options.model
  const record = logRecord(value) as unknown as ProviderResponseLogRecord
  const frames = record.frames.map(frame => ({ ...frame, event: frame.event ?? undefined }))
  try {
    const pending = adapter.observeResponse({ ...record, frames } as ProviderResponseLogRecord)
    void Promise.resolve(pending).catch(() => undefined)
  } catch { /* A diagnostic sink cannot veto a response. */ }
}

function encode(adapter: Adapter, request: ProviderRequest, state: Data, logging: boolean) {
  function build(signal: AbortSignal): Pending {
    signal.throwIfAborted()
    const method = adapter.buildBody
    const codec = !logging && Object.getOwnPropertyDescriptor(method, serializer)?.value
    if (typeof codec === 'function') {
      const encoded: unknown = codec.call(adapter, request)
      if (typeof encoded === 'string') return { encoded, passthrough: true }
      if (encoded !== undefined) throw new TypeError('Provider body codec must return a string')
    }
    const result = method.call(adapter, request)
    return raceWithSignal(Promise.resolve(result), signal).then(value => {
      state.value = value
      return { value, encoded: JSON.stringify(value) }
    })
  }
  return (signal: AbortSignal): Pending => {
    if (state.prepared) return state.prepared
    try { state.prepared = build(signal) } catch (error) { state.prepared = Promise.reject(error) }
    return state.prepared
  }
}

function translatorFor(adapter: Adapter, request: ProviderRequest, callbacks: Map<string, Callback>) {
  const translator = new TranslateBridge(events => adapter.translate(events, request))
  callbacks.set('translate', payload => translator.pull(payload))
  return translator
}

class GenerationStream {
  readonly data: Data = {}
  private direct?: ReturnType<Api['direct']>
  private dispatch(config: object, pipeline: object, dual: boolean) {
    this.direct ??= this.api.direct(bridgeHooks)
    return this.direct(config, pipeline, !!dual)
  }
  private readonly adapter: Adapter
  private readonly base: Adapter
  private readonly api: Api

  constructor(adapter: Adapter, base: Adapter, api: Api) {
    this.adapter = adapter
    this.base = base
    this.api = api
  }

  private prepareBody() { this.data.rust ??= this.api.prepared() }

  private loggers() {
    const { adapter, base } = this
    const logResponse = adapter.observeResponse !== base.observeResponse && !isResponseLogUnread(adapter)
    const logging = adapter.observeRequest !== base.observeRequest && !isRequestLogUnread(adapter)
    return { logging, logResponse }
  }

  open(generation: Generation, options: GenerateOptions, context?: Context): Dispatch {
    declareAttempt(context)
    const { request, bounds } = captureRequest(this.adapter, generation, options, context)
    const { adapter, base, api, data } = this
    const codec = adapter[adapterCodec]?.(request)
    const errorCode = code(adapter, base)
    const callbacks = new Map<string, Callback>()
    const translator = codec == null ? translatorFor(adapter, request, callbacks) : undefined
    const { logging, logResponse } = this.loggers()
    const config = {
      connection: request.connection, displayName: adapter.displayName,
      provider: options.provider, model: options.model,
      accept: 'text/event-stream', get path() { return adapter.endpointPath(request) },
      body: encode(adapter, request, data, logging), loggedBody: () => data.value,
      releaseSerializedBody: () => { delete data.prepared },
      signal: options.signal, context, errorCode,
      observeRequest: logging ? (record: ProviderRequestLogRecord) => adapter.observeRequest(record) : undefined,
    }
    const limits = { ...bounds, idleTimeoutMs: request.connection.streamIdleTimeoutMs }
    const pipeline = { limits, codec, logResponse }
    const route = generationRoute(adapter, translator)
    if (route === 'exchange') {
      const transportLimits = resolveTransportLimits(request.connection)
      const logs = logHooks(adapter, options, data, { logging, logResponse })
      Object.assign(config, { adapter, endpoint: endpointUrl, transportLimits, ...logs })
      return api.exchange(bridgeHooks, config, pipeline)
    }
    if (direct(logging, translator, logResponse)) {
      return this.dispatch(config, { ...pipeline, bounds }, route === 'dual')
    }
    if (logResponse) callbacks.set('responseLog', value => response(adapter, options, value as LogPayload))
    this.prepareBody()
    Object.assign(config, { preparedBody: data.rust })
    const dispatch = api.open([config, pipeline, callbacks], bridgeHooks)
    if (!translator) return dispatch
    return { ...dispatch, async close() { await dispatch.close(); translator.close() } }
  }
}

function declareAttempt(context?: Context) { context?.declareProviderAttemptAccounting?.() }

function generationRoute(adapter: Adapter, translator: unknown) {
  if (translator) return 'custom'
  const state = configured.hooks?.states?.get(adapter)
  if (!state) return 'custom'
  return state.builtin && state.options.protocol.id === 'copilot-dual' ? 'dual' : 'exchange'
}

function logHooks(adapter: Adapter, options: GenerateOptions, data: Data,
  { logging, logResponse }: { logging: boolean; logResponse: boolean }) {
  function logRequest(value: LogPayload) {
    const record = logRecord(value)
    record.body = data.value
    return adapter.observeRequest(record as unknown as ProviderRequestLogRecord)
  }
  return {
    ...(logging ? { logRequest, redactQueryUrl, redactHeaders } : {}),
    ...(logResponse ? { logResponse: (value: LogPayload) => response(adapter, options, value) } : {}),
  }
}

function direct(logging: boolean, translator: unknown, logResponse: boolean) {
  return !logging && !translator && !logResponse
}

function stream(api: Api, open: Open) {
  return api.forward(open, api.iterate, (_, error) => error, (controller, label) => {
    controller.abort(new Error(label + ' stream consumer stopped'))
  })
}

export function adapterHost(adapter: Adapter, prototype: Adapter, api: Api) {
  return {
    async list(provider: string, signal?: AbortSignal) {
      const { models } = await connect(adapter, provider, signal)
      if (models != null && !Array.isArray(models)) {
        throw new TypeError('this.captureConnection(...).models.map is not a function')
      }
      return models.map(entry => catalogModelInfo(provider, entry))
    },
    async resolve(provider: string, model: string, signal?: AbortSignal) {
      const connection = await connect(adapter, provider, signal, [undefined, model])
      return resolve(adapter, connection, provider, model).model
    },
    async prepare(provider: string, model: string, signal?: AbortSignal, context?: Context) {
      context?.declareProviderAttemptAccounting?.()
      const connection = await connect(adapter, provider, signal, [context, model])
      const generation = resolve(adapter, connection, provider, model)
      const owner = new GenerationStream(adapter, prototype, api)
      return { model: generation.model, stream: stream(api, (options, input = context) =>
        owner.open(generation, options, input)) }
    },
    stream: stream(api, async (options, context) => {
      context?.declareProviderAttemptAccounting?.()
      const connection = await connect(adapter, options.provider, options.signal, [context, options.model])
      const generation = resolve(adapter, connection, options.provider, options.model)
      return new GenerationStream(adapter, prototype, api).open(generation, options, context)
    }),
  }
}
