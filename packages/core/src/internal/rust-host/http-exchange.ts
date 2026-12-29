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
type Delivery = { rows: unknown[]; since: number | null }
type Batch = { commands: Action[]; result: Result | null; delivery?: Delivery }
type Advance = (receipt: string | number, data?: Uint8Array | string) => string | number
type Demand = { resume(): void } | { answer: number }
type Submit = (receipt: object | number, data?: Uint8Array | string) => void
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

function responseBody(teardown: AbortController, readAhead: boolean) {
  let reader: ReadableStreamDefaultReader<Uint8Array> | undefined
  // 0.1.19's bounded TransformStream holds one read ahead. Keep that pull visible
  // to the underlying source, but don't decode bytes or surface failure until demand.
  let buffered: ReturnType<ReadableStreamDefaultReader<Uint8Array>['read']> | undefined
  function prefetch() {
    if (!reader || !readAhead) return
    buffered = reader.read()
    void buffered.catch(() => undefined)
  }
  function read() {
    const result = buffered ?? reader!.read()
    buffered = undefined
    return result
  }
  function release(eof = false) {
    const active = reader
    reader = undefined
    buffered = undefined
    if (!active) return
    if (eof) return active.releaseLock()
    // A signal interrupts fetch immediately. The read race settles before
    // cancellation reaches the stream, after the caller's first reaction.
    if (!teardown.signal.aborted) return cancelReader(active)
    void Promise.resolve().then(() => active).then(cancelReader).catch(() => undefined)
  }
  function open(stream: ReadableStream<Uint8Array>) { reader = stream.getReader() }
  return { open, read, release, prefetch, active: () => reader !== undefined }
}

function http(bridge: Bridge, config: Config, teardown: AbortController, names: readonly string[]) {
  const connection = config.connection
  const { start, end } = attempts(config)
  // With a caller signal the consumer can abort between two rows of the same frame.
  const body = responseBody(teardown, config.signal === undefined && connection.signal === undefined)
  let encoded: string | undefined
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
    if (stream !== null) body.open(stream)
    return { kind: 'head', status, headers, body: stream !== null }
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
  async function execute(work: Exclude<Work, { action: 'read' }>, signal: AbortSignal, done: Done) {
    if (work.action === 'send') return done(await send(work, signal))
    if (work.action === 'body') {
      const value = await config.body(fuse(signal))
      encoded = value.encoded
      return encoded === undefined ? done({ kind: 'answer', value: {} }) : done({ kind: 'body' }, encoded)
    }
    const value = await effect(work, signal)
    done({ kind: 'answer', value })
  }
  return { execute, ...body }
}

function cancelReader(reader: ReadableStreamDefaultReader<Uint8Array>) {
  void Promise.resolve(reader.cancel(undefined)).catch(() => undefined)
  reader.releaseLock()
}

type Driver = {
  advance: Advance; network: ReturnType<typeof http>; faults: ReturnType<typeof errors>
  teardown: AbortController; label: string; signal: AbortSignal
}

function dispatcher({ network, faults }: Driver, submit: Submit, publish: (id: number, rows: unknown[]) => void) {
  const controllers = new Map<number, AbortController>()
  // Reader cancellation goes through release(). A read has no AbortSignal of its own.
  let reading: number | undefined
  async function read(id: number) {
    reading = id
    try {
      const row = await network.read()
      if (row.done) network.release(true)
      if (reading !== id) return
      reading = undefined
      submit(id, row.done ? undefined : row.value)
    } catch (error) {
      if (reading !== id) return
      reading = undefined
      submit({ id, kind: 'failed', error: failure(error) })
    }
  }
  function failure(error: unknown) {
    return RedirectError.is(error) ? { kind: 'redirect', status: error.status } : faults.capture(error)
  }
  function perform(work: Action) {
    const id = work.id
    switch (work.action) {
      case 'release': return network.release()
      case 'read': return void read(id)
      case 'cancel':
        if (reading === id) reading = undefined
        return cancel(controllers, id, faults.restore(work.reason as ErrorInfo))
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
      complete({ kind: 'failed', error: failure(error) })
    })
  }
  function close() {
    reading = undefined
    for (const id of controllers.keys()) cancel(controllers, id)
  }
  return { perform, close, read }
}

function defer(network: Driver['network'], submit: Submit, perform: (action: Action) => void) {
  return function delay(commands: Action[], delivery: Delivery) {
    const waiting: Action[] = []
    for (const work of commands) {
      if (work.action === 'read' || work.action === 'wait') waiting.push(work)
      else perform(work)
    }
    network.prefetch()
    function resume() {
      for (const work of waiting) {
        if (work.action === 'wait' && delivery.since !== null) {
          const ms = timerDelay(work.ms, delivery.since)
          if (ms <= 0) return submit({ kind: 'answer', id: work.id })
          perform({ ...work, ms })
        } else perform(work)
      }
    }
    return { resume }
  }
}

// Schedule relative to the last received bytes. Demand can have been withheld
// for an arbitrary amount of time before the iterator asks for another batch.
function timerDelay(ms: number, since: number) {
  let now: number
  try { now = performance.now() } catch { return 0 }
  if (typeof now !== 'number') return 0
  return Math.ceil(ms - Math.max(0, now - since))
}

function dispatchResult(result: string | number, actions: ReturnType<typeof dispatcher>,
  delay: ReturnType<typeof defer>, publish: (demand: Demand, rows: unknown[]) => void) {
  if (typeof result === 'number') return void actions.read(result)
  const packet = parse(result) as Batch
  if (packet.delivery) return publish(delay(packet.commands, packet.delivery), packet.delivery.rows)
  for (const command of packet.commands) actions.perform(command)
  return packet.result
}

function stream(driver: Driver) {
  const { advance, faults, teardown, label, signal } = driver
  const actions = dispatcher(driver, submit, (id, rows) => publish({ answer: id }, rows))
  const delay = defer(driver.network, submit, actions.perform)
  function publish(demand: Demand, rows: unknown[]) {
    acknowledgment = demand
    output.resolve({ done: false, value: rows })
  }
  const finished = deferred<void>()
  let output = deferred<IteratorResult<unknown[]>>()
  let acknowledgment: Demand | undefined
  let closed = false, cancelled = false
  function submit(receipt: object | number, data?: Uint8Array | string) {
    if (closed) return
    try {
      const result = advance(typeof receipt === 'number' ? receipt : stringify(receipt), data)
      const end = dispatchResult(result, actions, delay, publish)
      if (end) finish(end)
    } catch (error) { finish({ Err: faults.capture(error) }) }
  }
  function finish(result: Result) {
    closed = true
    signal.removeEventListener('abort', onAbort)
    actions.close()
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
        const demand = acknowledgment
        acknowledgment = undefined
        output = deferred<IteratorResult<unknown[]>>()
        if ('answer' in demand) submit({ kind: 'answer', id: demand.answer })
        else if (!cancelled && driver.network.active()) demand.resume()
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
