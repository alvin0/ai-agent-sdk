import type { Client, Tool } from '@modelcontextprotocol/client'
import type { McpConnectionHost } from './connection-host.ts'
import { McpOperationTimeoutError } from './operation-host.ts'

// Deadline and abort wiring for an already admitted host operation. Keep
// observing the transport promise even if cancellation wins the race.
async function transport<T>(timeout: number, message: string, caller: AbortSignal | undefined,
  invoke: (signal: AbortSignal) => Promise<T>): Promise<T> {
  const controller = new AbortController()
  const signal = caller === undefined ? controller.signal : AbortSignal.any([caller, controller.signal])
  signal.throwIfAborted()
  const timer = setTimeout(() => controller.abort(new McpOperationTimeoutError(message)), timeout)
  let abort: () => void
  try {
    return await new Promise<T>((resolve, reject) => {
      abort = () => reject(signal.reason)
      signal.addEventListener('abort', abort, { once: true })
      Promise.resolve(invoke(signal)).then(resolve, reject)
    })
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', abort!)
  }
}

export function callClient<T>(generation: Client, operation: (client: Client, signal: AbortSignal) => Promise<T>,
  timeout: number, message: string, recover: (client: Client, error: unknown) => Promise<never>): Promise<T> {
  return transport(timeout, message, undefined, signal =>
    Promise.resolve().then(() => operation(generation, signal))).catch(error => recover(generation, error))
}

type Start = (host: McpConnectionHost, client: Client, supplied: readonly Tool[] | undefined,
  caller: AbortSignal | undefined, hooks: object) => Promise<void> | void

// Both the caller and the next queue entry need the same settlement.
// The next entry must also run after a rejected transport or observer.
export function queueCatalog(host: McpConnectionHost, client: Client, supplied: readonly Tool[] | undefined,
  caller: AbortSignal | undefined, hooks: object, start: Start, release: (host: McpConnectionHost) => void) {
  const run = host.syncTail.then(() => start(host, client, supplied, caller, hooks)).finally(() => release(host))
  host.syncTail = run.catch(() => {})
  return run
}

export function listCatalog(client: Client, timeout: number, message: string, caller: AbortSignal | undefined,
  finish: (ok: boolean, response: unknown) => void) {
  return transport(timeout, message, caller, signal =>
    client.listTools(undefined, { cacheMode: 'refresh', signal })).then(
    response => finish(true, response), error => finish(false, error))
}
