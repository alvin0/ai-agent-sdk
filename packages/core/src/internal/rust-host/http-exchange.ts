import type {
  EndProviderAttemptInput, ModelInvocationContext, ProviderAttemptHandle, StartProviderAttemptInput,
} from '../../observation/report.ts'
import type { RustTaskBindings } from '../rust-runtime/task.ts'
import { deferred } from './executor.ts'
import { captureHttpHeaders } from './http-effects.ts'
import { RedirectError, waitForTimer } from './host.ts'

type Bridge = RustTaskBindings['providerHttpJsBridge']
type Connection = {
  signal?: AbortSignal
  headers: Record<string, string>
  baseUrl: string
  allowInsecureHttp?: boolean
  sensitiveHeaderNames?: string[]
  sensitiveQueryParamNames?: string[]
  fetch?: typeof fetch
}
type Wire = { encoded?: string }
type Config = {
  adapter: object
  connection: Connection
  provider: string
  model: string
  displayName: string
  context?: ModelInvocationContext
  signal?: AbortSignal
  path: string
  body(signal: AbortSignal): Wire | Promise<Wire>
  errorCode?(status: number, detail: string): string | undefined
  endpoint(base: string, path: string, allow: boolean): URL
  transportLimits: object
  redactQueryUrl?(value: string, names?: string[]): string
  redactHeaders?(value: Connection['headers'], names?: string[]): Record<string, string>
  logRequest?: (record: unknown) => unknown
  logResponse?: (record: unknown) => unknown
}
type Control = { action: 'release' } | { action: 'cancel'; reason: unknown } | { action: 'deliver'; rows: unknown[] }
type Work = { action: 'send'; method: string; url: string } | { action: 'read' } | { action: 'body' }
  | { action: 'wait'; ms: number } | { action: 'start'; info: StartProviderAttemptInput }
  | { action: 'end'; outcome: EndProviderAttemptInput } | { action: 'endpoint' } | { action: 'date'; text: string }
  | { action: 'classify'; failure: { status: number; detail: string } }
  | { action: 'requestLog'; record: unknown } | { action: 'responseLog'; record: unknown }
type Action = (Control | Work) & { id: number }
type ErrorInfo = { handle?: number; cause?: ErrorInfo; providerHttpError?: boolean }
type Result = { Ok: null } | { Err: ErrorInfo }
type Batch = { commands: Action[]; result: Result | null }
type Advance = (receipt: string, data?: Uint8Array | string) => string
type Done = (receipt: object, data?: Uint8Array | string) => void
const { parse, stringify } = JSON

function errors(bridge: Bridge, hooks: object) {
  const causes: unknown[] = []
  function capture(error: unknown) {
    const handle = causes.push(error) - 1
    return { handle, providerFailure: bridge('exchangeError', [error, undefined], hooks) }
  }
  function restore(error?: ErrorInfo): unknown {
    if (error?.providerHttpError) {
      return bridge('exchangeError', [error, { cause: restore(error.cause) }], hooks)
    }
    return error?.handle === undefined ? error : causes[error.handle]
  }
  return { capture, restore }
}

function attempts(config: Config) {
  let current: ProviderAttemptHandle | undefined
  let terminal: EndProviderAttemptInput | undefined
  function end(outcome: EndProviderAttemptInput) {
    terminal = outcome
    const attempt = current
    current = undefined
    attempt?.end(outcome)
  }
  async function start(info: StartProviderAttemptInput, signal: AbortSignal) {
    const attempt = await config.context?.startProviderAttempt?.(info, signal)
    current = attempt
    if (terminal) end(terminal)
    return attempt === undefined ? null : { attemptId: attempt.attemptId }
  }
  return { start, end }
}

type Address = { url: string; origin: string }
type Route = {
  base: string; path: string; allow: boolean; address: Address; ctor: unknown; join: Config['endpoint']
}
const routes = new WeakMap<object, Route>()

function address(config: Config, base: string, path: string, allow: boolean) {
  const ctor: unknown = Object.getOwnPropertyDescriptor(globalThis, 'URL')?.value
  const previous = routes.get(config.adapter)
  if (previous && previous.base === base && previous.path === path && previous.allow === allow
    && previous.join === config.endpoint && previous.ctor === ctor) return previous.address
  const url = config.endpoint(base, path, allow)
  const address = { url: url.href, origin: url.origin }
  rememberRoute(config.adapter, { base, path, allow, address, ctor, join: config.endpoint })
  return address
}

function rememberRoute(adapter: object, route: Route) {
  const { ctor, base, path, allow } = route
  if (typeof ctor === 'function' && typeof base === 'string' && typeof path === 'string'
    && typeof allow === 'boolean' && !/[?#]/u.test(route.address.url)) routes.set(adapter, route)
}

function endpoint(config: Config) {
  const { connection } = config
  const result = address(config, connection.baseUrl, config.path, connection.allowInsecureHttp ?? false)
  if (!config.redactQueryUrl) return result
  return { ...result, logUrl: config.redactQueryUrl(result.url, connection.sensitiveQueryParamNames) }
}

function http(bridge: Bridge, config: Config, teardown: AbortController, names: readonly string[]) {
  const connection = config.connection
  const { start, end } = attempts(config)
  let encoded: string | undefined
  let reader: ReadableStreamDefaultReader<Uint8Array> | undefined
  const fuse = (signal: AbortSignal) => AbortSignal.any([signal, teardown.signal])
  async function send(work: Extract<Work, { action: 'send' }>, signal: AbortSignal) {
    const fetch = connection.fetch ?? globalThis.fetch
    const response = await fetch(work.url, {
      method: work.method, headers: connection.headers, redirect: 'manual', signal: fuse(signal),
      ...(encoded === undefined ? {} : { body: encoded }),
    })
    bridge('exchangeHead', [response, work.url, signal], { RedirectError })
    const status = response.status
    const headers = captureHttpHeaders(response.headers, names)
    const stream = response.body
    if (stream !== null) reader = stream.getReader()
    return { kind: 'head', status, headers, body: stream !== null }
  }
  function release(eof = false) {
    const active = reader
    reader = undefined
    if (!active) return
    if (eof) return active.releaseLock()
    // A signal interrupts fetch immediately. The read race settles before
    // cancellation reaches the stream, after the caller's first reaction.
    if (!teardown.signal.aborted) return cancelReader(active)
    void Promise.resolve().then(() => active).then(cancelReader).catch(() => undefined)
  }
  function effect(work: Work, signal: AbortSignal) {
    switch (work.action) {
      case 'start': return start(work.info, fuse(signal))
      case 'end': return end(work.outcome)
      case 'endpoint': return endpoint(config)
      case 'date': return Date.parse(work.text)
      case 'classify': {
        const classify = config.errorCode
        return classify?.(work.failure.status, work.failure.detail)
      }
      case 'wait': return waitForTimer(work.ms, signal, false)
      case 'requestLog': return config.logRequest!(work.record)
      case 'responseLog': return config.logResponse!(work.record)
    }
    return undefined
  }
  async function execute(work: Work, signal: AbortSignal, done: Done) {
    if (work.action === 'read') {
      const row = await reader!.read()
      if (row.done) release(true)
      return done({ kind: row.done ? 'eof' : 'read' }, row.value)
    }
    if (work.action === 'send') return done(await send(work, signal))
    if (work.action === 'body') {
      const value = await config.body(fuse(signal))
      encoded = value.encoded
      return encoded === undefined ? done({ kind: 'answer', value: {} }) : done({ kind: 'body' }, encoded)
    }
    const value = await effect(work, signal)
    done({ kind: 'answer', value })
  }
  return { execute, release }
}

function cancelReader(reader: ReadableStreamDefaultReader<Uint8Array>) {
  void Promise.resolve(reader.cancel(undefined)).catch(() => undefined)
  reader.releaseLock()
}

type Driver = {
  advance: Advance; network: ReturnType<typeof http>; faults: ReturnType<typeof errors>
  teardown: AbortController; label: string; signal: AbortSignal
}

function dispatcher({ network, faults }: Driver, submit: Done, publish: (id: number, rows: unknown[]) => void) {
  const controllers = new Map<number, AbortController>()
  function perform(work: Action) {
    const id = work.id
    switch (work.action) {
      case 'release': return network.release()
      case 'cancel': return cancel(controllers, id, faults.restore(work.reason as ErrorInfo))
      case 'deliver':
        return publish(id, work.rows)
    }
    const controller = new AbortController()
    controllers.set(id, controller)
    const complete: Done = (reply, data) => {
      if (controllers.delete(id)) submit({ id, ...reply }, data)
    }
    void network.execute(work, controller.signal, complete).catch(error => {
      if (!controllers.has(id)) return
      const cause = RedirectError.is(error) ? { kind: 'redirect', status: error.status } : faults.capture(error)
      complete({ kind: 'failed', error: cause })
    })
  }
  function close() { for (const id of controllers.keys()) cancel(controllers, id) }
  return { perform, close }
}

function stream(driver: Driver) {
  const { advance, faults, teardown, label, signal } = driver
  const { perform, close } = dispatcher(driver, submit, (id, rows) => {
    acknowledgment = id
    output.resolve({ done: false, value: rows })
  })
  const finished = deferred<void>()
  let output = deferred<IteratorResult<unknown[]>>()
  let acknowledgment: number | undefined
  let closed = false
  let cancelled = false
  function submit(receipt: object, data?: Uint8Array | string) {
    if (closed) return
    try {
      const packet = parse(advance(stringify(receipt), data)) as Batch
      for (const command of packet.commands) perform(command)
      if (packet.result) finish(packet.result)
    } catch (error) { finish({ Err: faults.capture(error) }) }
  }
  function finish(result: Result) {
    closed = true
    signal.removeEventListener('abort', onAbort)
    close()
    finished.resolve()
    if (acknowledgment !== undefined) output = deferred<IteratorResult<unknown[]>>()
    if ('Err' in result) {
      void output.promise.catch(() => undefined)
      output.reject(faults.restore(result.Err))
    } else output.resolve({ done: true, value: undefined })
  }
  function stop(reason: unknown, consumer: boolean) {
    if (closed || cancelled) return
    cancelled = true
    teardown.abort(reason)
    submit({ kind: 'abort', reason: consumer ? { consumerStopped: true } : faults.capture(reason) })
  }
  function onAbort() { stop(signal.reason, false) }
  signal.addEventListener('abort', onAbort, { once: true })
  if (signal.aborted) onAbort()
  else submit({ kind: 'begin' })
  return {
    [Symbol.asyncIterator]() { return this },
    next() {
      if (!closed && acknowledgment !== undefined) {
        const id = acknowledgment
        acknowledgment = undefined
        output = deferred<IteratorResult<unknown[]>>()
        submit({ kind: 'answer', id })
      }
      return output.promise
    },
    async return() {
      stop(new Error(label + ' stream consumer stopped'), true)
      await finished.promise
      return { done: true as const, value: undefined }
    },
  }
}

function cancel(controllers: Map<number, AbortController>, id: number, reason?: unknown) {
  const controller = controllers.get(id)
  controllers.delete(id)
  controller?.abort(reason)
}

type Plan = { reusable: boolean; start(): Advance; selected: readonly string[] }
const plans = new WeakMap<object, { packet: string; bridge: Bridge; plan: Plan }>()

// Capture the options on every request, including callbacks which can change
// the wire policy. Only an identical packet can reuse a validated Rust plan.
function prepare(adapter: object, bridge: Bridge, hooks: object, packet: string) {
  const last = plans.get(adapter)
  if (last?.bridge === bridge && last.packet === packet) return last.plan
  const plan = bridge('generationExchange', [packet], hooks) as Plan
  if (plan.reusable) plans.set(adapter, { packet, bridge, plan })
  return plan
}

/** Bind the captured codec, endpoint and hooks to an exchange for this physical attempt. */
export function openExchange(bridge: Bridge, hooks: object, config: Config, pipeline: object) {
  const { displayName: label, provider, model, connection, context, errorCode, transportLimits } = config
  const signals = [connection.signal, config.signal].filter((s): s is AbortSignal => s !== undefined)
  const signal = AbortSignal.any(signals)
  const teardown = new AbortController()
  const headers = config.redactHeaders
    ? Object.entries(config.redactHeaders(connection.headers, connection.sensitiveHeaderNames))
    : Object.entries(connection.headers).map(([key, value]) => [key, typeof value === 'string' ? '' : value])
  const facts = { displayName: label, provider, model, headers,
    sensitiveHeaderNames: connection.sensitiveHeaderNames,
    pipeline, transportLimits, admission: context?.startProviderAttempt !== undefined,
    errorCode: errorCode !== undefined,
    logRequest: config.logRequest !== undefined }
  const plan = prepare(config.adapter, bridge, hooks, stringify(facts))
  const advance = plan.start()
  const network = http(bridge, config, teardown, plan.selected)
  const source = stream({ advance, network, faults: errors(bridge, hooks), teardown, label, signal })
  return { source, signal, teardown, label }
}
