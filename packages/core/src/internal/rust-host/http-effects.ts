import { bodyResponse } from "./freeze-packet.ts"

// Delegate demand, IteratorClose and concurrent next()/return() ordering to
// the host's async generator. The provider operation owns all stream policy.
type Direct = {
  source: AsyncIterable<unknown>
  teardown: AbortController
  label: string
  signal?: AbortSignal
  retired?(): boolean
}
type Dispatch = { close(): unknown } | Direct
const streams = new WeakSet<object>()

/** A forwarded HTTP iterator may still have rows from a single read after yielding its first chunk. */
export function isHttpStream(iterator: object) { return streams.has(iterator) }

export function forwardHttpStream(
  open: (options: unknown, context?: unknown) => Dispatch | Promise<Dispatch>,
  iterate: (dispatch: Dispatch) => AsyncIterable<unknown>,
  classify: (dispatch: Dispatch, error: unknown) => unknown,
  abort: (controller: AbortController, label: string) => void,
) {
  return function stream(options: unknown, context?: unknown): AsyncGenerator<unknown> {
    const iterator = forward()
    streams.add(iterator)
    async function* forward(): AsyncGenerator<unknown> {
      const dispatch = await open(options, context)
      try {
        const source = 'source' in dispatch ? dispatch.source : iterate(dispatch)
        const port = bodyPort(dispatch)
        for await (const value of source) {
          if ('source' in dispatch && Array.isArray(value)) {
            yield* packetRows(iterator, dispatch, value, port)
          } else {
            if (port) bodies.set(iterator, port)
            yield value
          }
        }
      } catch (error) {
        throw classify(dispatch, error)
      } finally {
        bodies.delete(iterator)
        await ('teardown' in dispatch ? abort(dispatch.teardown, dispatch.label) : dispatch.close())
      }
    }
    return iterator
  }
}

type Port = { advanceBody: Advance }

function bodyPort(dispatch: Dispatch) {
  if ('source' in dispatch && 'advanceBody' in dispatch.source) return dispatch.source as Port
  return undefined
}

// Only transfer demand to the session cursor at a packet boundary. Early
// return closes the private iterator without acknowledging leftover rows.
async function* packetRows(owner: object, dispatch: Direct, values: unknown[], port?: Port) {
  for (let i = 0; i < values.length; i++) {
    if (i > 0) await Promise.resolve()
    if (dispatch.signal?.aborted || dispatch.retired?.()) return
    if (port && i + 1 === values.length) bodies.set(owner, port)
    yield values[i]
  }
}

type Reader = ReadableStreamDefaultReader<Uint8Array>
export type ConsumeBody = (feed: object, bytes: Uint8Array | undefined, read: BodyRead, opened: number) => string
export type BodyRead = { id: number; start: number; consume: ConsumeBody; wait?: { openedAt: number; wakeAt?: number } }
type Feed = { free?(): void }
type Answer = string | number | undefined | [Reader, number, Feed]
const body = { demand: 0, bytes: 1, end: 2, fail: 3, wake: 4, resume: 5 } as const
type Advance = (op: typeof body[keyof typeof body], value: unknown, now: number) => Answer
const generatorNext = (async function* () {})().next
const bodies = new WeakMap<object, { advanceBody: Advance }>()

// A body has one timer. Rust knows whether a wake belongs to the current read.
function idleTimer(advance: Advance) {
  let timer: ReturnType<typeof setTimeout> | undefined
  function arm(delay: number) {
    if (timer === undefined && delay >= 0) timer = setTimeout(wake, delay)
  }
  function wake() {
    timer = undefined
    const delay = advance(body.wake, undefined, performance.now())
    if (typeof delay === "number") arm(delay)
  }
  return { arm, close() { if (timer !== undefined) clearTimeout(timer) } }
}

export function bodyPackets(source: AsyncIterator<unknown>) {
  const port = bodies.get(source)
  if (!port || source.next !== generatorNext) return
  bodies.delete(source)
  let send: Advance | undefined = port.advanceBody
  const advance: Advance = (op, value, now) => send?.(op, value, now)
  const timer = idleTimer(advance)
  let reader: Reader
  let feed: Feed | undefined

  function step(read?: BodyRead, bytes?: Uint8Array) {
    const wait = read?.wait
    if (!send || !feed || !read || !wait || wait.wakeAt !== undefined) {
      return advance(bytes === undefined ? body.demand : body.bytes, bytes, performance.now())
    }
    const reply = read.consume(feed, bytes, read, wait.openedAt)
    if (!reply) return advance(body.resume, undefined, performance.now())
    return bodyResponse(reply)
  }
  async function readBody(read?: BodyRead) {
    let result
    try { result = await reader.read() }
    catch (error) { return advance(body.fail, error, performance.now()) }
    return result.done ? advance(body.end, undefined, performance.now()) : step(read, result.value)
  }
  return {
    close() { send = undefined; timer.close(); feed?.free?.(); feed = undefined },
    async read(read?: BodyRead) {
      let answer = step(read)
      for (;;) {
        if (typeof answer === "string" || answer === undefined) return answer
        if (Array.isArray(answer)) [reader, answer, feed] = answer
        timer.arm(answer)
        answer = await readBody(read)
      }
    },
  }
}

// Capture only the live fields of a prepared operation. The transport
// bounds stay in Rust. Keep property names for nested serialization hooks.
export function captureHttpOperation(
  display: string, provider: string, model: string,
  connection: { headers: object; sensitiveHeaderNames?: readonly string[] },
  idleTimeoutMs: unknown, codec: unknown, context: { startProviderAttempt?: unknown } | undefined, classifier: unknown,
): string {
  // Direct sends use the original headers at fetch. Preserve descriptor reads and
  // shape errors here without serializing any credential into the admission.
  const headers = Object.entries(connection.headers).map(([name, value]) =>
    [name, typeof value === 'string' ? '' : value])
  return JSON.stringify([display, provider, model, headers,
    connection.sensitiveHeaderNames, { limits: { idleTimeoutMs }, codec },
    typeof context?.startProviderAttempt, typeof classifier])
}

// Preserve both content-type reads. The first belongs to media probing,
// the second to the ordered header collection requested by Rust.
export function captureHttpHeaders(headers: Headers, names: readonly string[]): [string, string][] {
  headers.get('content-type')
  const entries: [string, string][] = []
  for (const name of names) {
    const value = headers.get(name)
    if (value !== null) entries.push([name, value])
  }
  return entries
}

// Native await assimilates host thenables. The operation owns ticket allocation,
// cancellation and settlement, including races between timers and fetch.
type Resume = (ticket: number, reply: unknown, receiver: Resume) => void
export async function awaitProviderEffect(
  value: unknown, ticket: number, resume: Resume,
): Promise<void> {
  let result: unknown
  try {
    result = await (ticket < 0 ? Promise.reject(value) : value)
  } catch (error) {
    resume(-Math.abs(ticket), error, resume)
    return
  }
  resume(ticket, result, resume)
}
