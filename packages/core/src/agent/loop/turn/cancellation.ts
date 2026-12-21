import { streamAbortName, streamAbortMessage } from '../../../internal/rust-host/abort-diagnostics.ts'
import { AbortRace } from '../../../stream/abort-race.ts'

export class StreamAbortError extends Error {
  constructor(override readonly cause: unknown) {
    super(streamAbortMessage)
    this.name = streamAbortName
  }
}

/** Races each read of one stream against the run signal, rejecting with {@link StreamAbortError}. */
export class StreamAbortRace extends AbortRace {
  constructor(signal: AbortSignal) {
    super(signal, reason => new StreamAbortError(reason))
  }
}

export async function nextValueWithAbort<T>(pending: Promise<T>, signal: AbortSignal): Promise<T> {
  if (signal.aborted) {
    void pending.catch(() => undefined)
    throw new StreamAbortError(signal.reason)
  }
  return await new Promise<T>((resolve, reject) => {
    const abort = () => {
      signal.removeEventListener('abort', abort)
      reject(new StreamAbortError(signal.reason))
    }
    signal.addEventListener('abort', abort, { once: true })
    void pending.then(
      value => { signal.removeEventListener('abort', abort); resolve(value) },
      error => { signal.removeEventListener('abort', abort); reject(error) },
    )
  })
}
