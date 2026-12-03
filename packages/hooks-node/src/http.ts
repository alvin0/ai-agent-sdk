import { resolve } from 'node:path'
import type { HookEventName, HookHandler } from '@alvin0/ai-agent-sdk-core/agent'
import {
  HookHandlerError, mapOutput, maxOutputBytes, parseObject, timeoutMs, wireJson, type HookTransportOptions,
} from './protocol.ts'

export interface HttpHookOptions extends HookTransportOptions {
  readonly url: string | URL
  readonly headers?: Readonly<Record<string, string>>
  readonly allowedEnvVars?: readonly string[]
  readonly fetch?: typeof globalThis.fetch
  /** Maximum response body size in bytes. Defaults to 1 MiB. */
  readonly maxOutputBytes?: number
}

export function httpHook<E extends HookEventName = HookEventName>(options: HttpHookOptions): HookHandler<E> {
  return createHttpHook(options)
}

export function createHttpHook<E extends HookEventName = HookEventName>(
  options: HttpHookOptions, expandProjectPlaceholder = false,
): HookHandler<E> {
  const deadline = timeoutMs(options.timeoutMs)
  const maxBytes = maxOutputBytes(options.maxOutputBytes)
  const allowed = new Set(options.allowedEnvVars)
  return async input => {
    const controller = new AbortController()
    const signal = AbortSignal.any([controller.signal, input.signal])
    const timer = setTimeout(() => {
      controller.abort(new HookHandlerError(`HTTP hook timed out after ${deadline} ms`))
    }, deadline)
    let rejectOnAbort: (() => void) | undefined
    try {
      signal.throwIfAborted()
      const cwd = resolve(options.projectDir ?? process.cwd())
      const headers = new Headers()
      for (const [key, value] of Object.entries(options.headers ?? {})) {
        headers.set(key, value.replace(/\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)/g,
          (token, braced: string | undefined, bare: string | undefined) => {
            if (expandProjectPlaceholder && token === '${HOOK_PROJECT_DIR}') return cwd
            const name = braced ?? bare ?? ''
            if (!allowed.has(name)) return ''
            return name === 'HOOK_PROJECT_DIR' ? cwd : process.env[name] ?? ''
          }))
      }
      headers.set('content-type', 'application/json')
      const aborted = new Promise<never>((_resolve, reject) => {
        rejectOnAbort = () => {
          reject(signal.reason instanceof HookHandlerError
            ? signal.reason : new HookHandlerError('HTTP hook aborted', { cause: signal.reason }))
        }
        signal.addEventListener('abort', rejectOnAbort, { once: true })
      })
      const request = async (): Promise<string> => {
        const response = await (options.fetch ?? globalThis.fetch)(options.url, {
          method: 'POST', headers, body: wireJson(input, cwd),
          signal, redirect: 'error',
        })
        if (signal.aborted || !response.ok) {
          void response.body?.cancel().catch(() => undefined)
          signal.throwIfAborted()
          throw new HookHandlerError(`HTTP hook returned status ${response.status}`)
        }
        return readBody(response, signal, maxBytes)
      }
      const body = await Promise.race([aborted, request()])
      if (body === '') return
      const json = parseObject(body)
      if (!json) throw new HookHandlerError('HTTP hook response must be one JSON object or empty')
      return mapOutput(input.hookEventName, json, options.onDiagnostic)
    } catch (error) {
      if (error instanceof HookHandlerError) throw error
      throw new HookHandlerError('HTTP hook failed', { cause: error })
    } finally {
      clearTimeout(timer)
      if (rejectOnAbort) signal.removeEventListener('abort', rejectOnAbort)
    }
  }
}

async function readBody({ body, headers }: Response, signal: AbortSignal, limit: number): Promise<string> {
  const overflow = `HTTP hook response exceeded ${limit} bytes`
  if (Number(headers.get('content-length')) > limit) {
    void body?.cancel().catch(() => undefined)
    throw new HookHandlerError(overflow)
  }
  if (!body) return ''
  const reader = body.getReader()
  const cancel = (): void => { void reader.cancel(signal.reason).catch(() => undefined) }
  signal.addEventListener('abort', cancel, { once: true })
  try {
    const decoder = new TextDecoder()
    let text = ''
    let bytes = 0
    for (;;) {
      const { done, value } = await reader.read()
      if (done) return text + decoder.decode()
      bytes += value.byteLength
      if (bytes > limit) {
        void reader.cancel().catch(() => undefined)
        throw new HookHandlerError(overflow)
      }
      text += decoder.decode(value, { stream: true })
    }
  } finally {
    signal.removeEventListener('abort', cancel)
    reader.releaseLock()
  }
}
