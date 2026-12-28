// Delegate demand, IteratorClose and concurrent next()/return() ordering to
// the host's async generator. The provider operation owns all stream policy.
type Dispatch = { close(): unknown } | { source: AsyncIterable<unknown>; teardown: AbortController; label: string }
export function forwardHttpStream(
  open: (options: unknown, context?: unknown) => Dispatch | Promise<Dispatch>,
  iterate: (dispatch: Dispatch) => AsyncIterable<unknown>,
  classify: (dispatch: Dispatch, error: unknown) => unknown,
  abort: (controller: AbortController, label: string) => void,
) {
  return function stream(options: unknown, context?: unknown): AsyncGenerator<unknown> {
    const iterator = forward()
    async function* forward() {
      const dispatch = await open(options, context)
      try {
        const source = 'source' in dispatch ? dispatch.source : iterate(dispatch)
        if ('source' in dispatch && 'advanceBody' in source) {
          bodies.set(iterator, source as { advanceBody: Advance })
        }
        for await (const value of source) yield value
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

type Reader = ReadableStreamDefaultReader<Uint8Array>
type Answer = string | number | undefined | [Reader, number]
const body = { demand: 0, bytes: 1, end: 2, fail: 3, wake: 4 } as const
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

async function readBody(reader: Reader, advance: Advance) {
  let result
  try { result = await reader.read() }
  catch (error) { return advance(body.fail, error, performance.now()) }
  return advance(result.done ? body.end : body.bytes, result.value, performance.now())
}

export function bodyPackets(source: AsyncIterator<unknown>) {
  const port = bodies.get(source)
  if (!port || source.next !== generatorNext) return
  bodies.delete(source)
  let send: Advance | undefined = port.advanceBody
  const advance: Advance = (op, value, now) => send?.(op, value, now)
  const timer = idleTimer(advance)
  let reader: Reader
  return {
    close() { send = undefined; timer.close() },
    async read() {
      let answer = advance(body.demand, undefined, performance.now())
      for (;;) {
        if (typeof answer === "string" || answer === undefined) return answer
        if (Array.isArray(answer)) [reader, answer] = answer
        timer.arm(answer)
        answer = await readBody(reader, advance)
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
  return JSON.stringify([display, provider, model, Object.entries(connection.headers),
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
