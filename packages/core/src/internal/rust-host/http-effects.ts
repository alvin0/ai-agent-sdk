// Delegate demand, IteratorClose and concurrent next()/return() ordering to
// the host's async generator. The provider operation owns all stream policy.
type Dispatch = { close(): unknown } | { source: AsyncIterable<unknown>; teardown: AbortController; label: string }
export function forwardHttpStream(
  open: (options: unknown, context?: unknown) => Dispatch | Promise<Dispatch>,
  iterate: (dispatch: Dispatch) => AsyncIterable<unknown>,
  classify: (dispatch: Dispatch, error: unknown) => unknown,
  abort: (controller: AbortController, label: string) => void,
) {
  return async function* (options: unknown, context?: unknown): AsyncGenerator<unknown> {
    const dispatch = await open(options, context)
    try {
      const source = 'source' in dispatch ? dispatch.source : iterate(dispatch)
      for await (const value of source) yield value
    } catch (error) {
      throw classify(dispatch, error)
    } finally {
      await ('teardown' in dispatch ? abort(dispatch.teardown, dispatch.label) : dispatch.close())
    }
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
