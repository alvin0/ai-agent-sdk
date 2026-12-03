import { normalizeCode, resolveCodeModeLimits } from '@alvin0/ai-agent-sdk-code-mode'
import { existsSync } from 'node:fs'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { wallTimer } from './wall-timer.ts'
import { Worker } from 'node:worker_threads'
import type {
  CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult,
} from '@alvin0/ai-agent-sdk-code-mode'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'

export interface QuickJsExecutorObserver {
  /** Best-effort diagnostics; a throwing observer does not affect execution or cleanup. */
  workerStarted?(): void
  workerExited?(): void
}

export interface QuickJsCodeExecutorOptions {
  /**
   * `async` (default): code is the body of an async function; `await` and
   * `Promise.all` work, children still run one at a time.
   * `sync`: code is the body of a synchronous function; `callTool` returns
   * the value directly. Standalone async arrows can await these calls.
   */
  readonly mode?: 'async' | 'sync'
  /**
   * Path or `file:` URL of `quickjs-emscripten`'s ESM entry. Defaults to the
   * copy this package depends on. A missing entry fails closed with
   * `EXECUTOR_UNAVAILABLE`.
   */
  readonly quickjsEntry?: string
  /** V8 old-generation cap for the worker thread hosting the WASM guest. Default 64 MB. */
  readonly workerHeapMb?: number
  /** Largest host reply (tool result) passed into the guest, in bytes. Default 256 KiB. */
  readonly maxReplyBytes?: number
  readonly observer?: QuickJsExecutorObserver
}

interface WorkerMessage {
  readonly type: string
  readonly id?: number
  readonly tool?: string
  readonly args?: JsonValue
  readonly retain?: boolean
  readonly handle?: string
  readonly value?: unknown
  readonly code?: string
  readonly message?: string
}

const DEFAULT_WORKER_HEAP_MB = 64
const DEFAULT_MAX_REPLY_BYTES = 256 * 1024

function positive(value: number, name: string): number {
  if (!Number.isSafeInteger(value) || value <= 0) throw new RangeError(`${name} must be a positive safe integer`)
  return value
}

function defaultEntry(): string | undefined {
  try { return import.meta.resolve('quickjs-emscripten') } catch { return undefined }
}

/** Normalize a path or URL to a `file:` URL string the worker can import. */
function entryUrl(entry: string): { readonly url: string; readonly path: string } | undefined {
  try {
    const url = entry.startsWith('file:') ? new URL(entry) : pathToFileURL(entry)
    return { url: url.href, path: fileURLToPath(url) }
  } catch { return undefined }
}

/** Forward one guest request to the bridge and post the answer back. */
function answer(post: ReturnType<typeof replyToWorker>, bridge: CodeModeBridge,
  message: WorkerMessage, settled: () => boolean): void {
  const id = message.id
  if (id === undefined) return
  if (message.type === 'load') {
    const loaded = bridge.load(String(message.handle))
    post(loaded.ok
      ? { id, ok: true, body: { value: loaded.value, schema: loaded.schema, provenance: loaded.provenance } }
      : { id, ok: false, code: loaded.code, message: loaded.message })
    return
  }
  const refused = { id, ok: false, code: 'PROGRAM_CLOSED', message: 'the host refused the call' }
  const args = message.args === undefined ? {} : message.args
  void bridge.call(String(message.tool), args, { retain: message.retain === true }).then((result) => {
    if (settled()) return
    if (!result.ok) {
      post({ id, ok: false, code: result.code, message: result.message })
      return
    }
    post({ id, ok: true, body: {
      value: result.value, schema: result.schema,
      ...result.handle === undefined ? {} : { handle: result.handle },
      ...result.retainRefused === undefined ? {} : { retainRefused: result.retainRefused },
    } })
  }, () => { if (!settled()) post(refused) })
}

const failure = (code: string, message: string): CodeModeRunResult => ({ logs: [], error: { code, message } })

interface WorkerRun {
  settled: boolean
  readonly dropped: BigInt64Array
  readonly wake: Int32Array | undefined
}

function replyToWorker(worker: Worker, run: WorkerRun) {
  return (message: { id: number } & Record<string, unknown>) => {
    try {
      worker.postMessage(message)
    } catch {
      worker.postMessage({ id: message.id, ok: false, code: 'TOOL_RESULT_UNCLONEABLE',
        message: 'the host reply could not be cloned' })
    }
    if (run.wake) {
      Atomics.add(run.wake, 0, 1)
      Atomics.notify(run.wake, 0)
    }
  }
}

/** Settle one run from the worker's messages, the wall-clock timer and the abort signal. */
function settleWorker(
  worker: Worker, request: CodeModeRequest, bridge: CodeModeBridge, run: WorkerRun,
): Promise<CodeModeRunResult> {
  const { limits, signal } = request
  const logs: string[] = []
  const post = replyToWorker(worker, run)
  const isSettled = (): boolean => run.settled
  return new Promise<CodeModeRunResult>((settle) => {
    const cancelTimer = wallTimer(request, () => finish(failure('PROGRAM_DEADLINE',
      `the program exceeded ${String(limits.wallMs)}ms`)))
    const abort = (): void => finish(failure('TOOL_ABORTED', 'the program was cancelled'))
    function finish(result: CodeModeRunResult): void {
      if (run.settled) return
      run.settled = true
      cancelTimer()
      signal.removeEventListener('abort', abort)
      const entries = Number(Atomics.load(run.dropped, 0))
      const bytes = Number(Atomics.load(run.dropped, 1))
      settle({ ...result, logs, ...entries ? { logsDropped: { entries, bytes } } : {} })
    }
    if (signal.aborted) { abort(); return }
    signal.addEventListener('abort', abort, { once: true })
    worker.on('message', (message: WorkerMessage) => {
      if (run.settled) return
      try {
        if (message.type === 'log') logs.push(String(message.value))
        else if (message.type === 'result') finish({ logs: [], result: message.value as JsonValue })
        else if (message.type === 'error') finish(failure(String(message.code), String(message.message)))
        else if (message.type === 'call' || message.type === 'load') answer(post, bridge, message, isSettled)
      } catch {
        finish(failure('EXECUTOR_FAILED', 'the host could not process the program request'))
      }
    })
    worker.once('error', error => finish(failure('EXECUTOR_FAILED',
      error instanceof Error ? error.message.slice(0, 256) : 'executor failed')))
    worker.once('exit', exitCode => finish(failure('EXECUTOR_EXITED',
      `the executor exited with code ${String(exitCode)}`)))
  })
}

/**
 * Runs code in a QuickJS/WASM guest inside a Node worker. The guest has no
 * filesystem, network, environment or module access; its only way out is the
 * bridge. The worker itself is ordinary host code (spawned with an empty
 * `env`) and is not a security boundary by itself.
 */
export function createQuickJsCodeExecutor(options: QuickJsCodeExecutorOptions = {}): CodeModeExecutor {
  const mode = options.mode ?? 'async'
  if (mode !== 'async' && mode !== 'sync') throw new TypeError('mode must be "async" or "sync"')
  const workerHeapMb = positive(options.workerHeapMb ?? DEFAULT_WORKER_HEAP_MB, 'workerHeapMb')
  const maxReplyBytes = positive(options.maxReplyBytes ?? DEFAULT_MAX_REPLY_BYTES, 'maxReplyBytes')
  const workerFile = new URL(mode === 'async' ? './worker-async.mjs' : './worker-sync.mjs', import.meta.url)
  const observe = (kind: keyof QuickJsExecutorObserver): void => {
    try { options.observer?.[kind]?.() } catch { /* observers do not own the worker lifecycle */ }
  }

  return {
    id: `quickjs-${mode}`,
    callStyle: mode === 'sync' ? 'direct' : 'await',
    async execute(request, bridge): Promise<CodeModeRunResult> {
      const entry = entryUrl(options.quickjsEntry ?? defaultEntry() ?? '')
      // Fail closed: no executor means no run, never host-side evaluation.
      if (entry === undefined || !existsSync(entry.path)) {
        return failure('EXECUTOR_UNAVAILABLE', 'the code executor is not installed')
      }
      let limits: CodeModeRequest['limits']
      try { limits = resolveCodeModeLimits(request.limits) } catch (error) {
        return failure('INVALID_EXECUTOR_CONFIG', error instanceof Error ? error.message : 'Invalid executor limits')
      }
      if (Buffer.byteLength(request.code) > limits.maxSourceBytes) {
        return failure('PROGRAM_SOURCE_TOO_LARGE', 'program source exceeds the byte limit')
      }
      const code = normalizeCode(request.code, mode)
      const wake = mode === 'sync' ? new Int32Array(new SharedArrayBuffer(4)) : undefined
      const run = { settled: false, dropped: new BigInt64Array(new SharedArrayBuffer(16)), wake }
      const worker = new Worker(workerFile, {
        workerData: {
          code, wake, prelude: request.prelude, dropped: run.dropped, quickjsEntry: entry.url, catalog: request.catalog,
          limits: {
            maxLogBytes: limits.maxLogBytes, cpuMs: limits.cpuMs, heapBytes: limits.memoryBytes,
            // The raw source was checked before generating the guest wrapper.
            maxSourceBytes: Buffer.byteLength(code),
            maxProjectionBytes: limits.maxResultBytes, maxReplyBytes,
          },
        },
        // A file-backed worker cannot inherit the input type used by an eval or stdin host.
        ...(process.execArgv.some(arg => arg === '--input-type' || arg.startsWith('--input-type='))
          ? { execArgv: [] } : {}),
        env: {}, stdout: true, stderr: true,
        resourceLimits: { maxOldGenerationSizeMb: workerHeapMb, maxYoungGenerationSizeMb: 16 },
      })
      const exited = new Promise<void>(resolve => worker.once('exit', () => { observe('workerExited'); resolve() }))
      try {
        observe('workerStarted')
        return await settleWorker(worker, { ...request, limits }, bridge, run)
      } finally {
        run.settled = true
        await worker.terminate()
        await exited
      }
    },
  }
}
