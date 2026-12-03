import { Worker } from 'node:worker_threads'
import { existsSync } from 'node:fs'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'
import type { ProgramToolObserver } from '../../../../samples/programmatic-tools/program-tool.ts'
import type { CodeModeExecutor, CodeModeRunResult } from './executor.ts'
import { HumanWait, startWallClock } from './wall.ts'

export function quickjs(options: { quickjsEntry: string; observer?: ProgramToolObserver; wait?: HumanWait }): CodeModeExecutor {
  return {
    id: 'quickjs-async',
    async execute(request, port) {
      const { limits } = request
      const { quickjsEntry } = options
      if (!existsSync(quickjsEntry)) return {logs: [], error: { code: 'EXECUTOR_UNAVAILABLE', message: 'the program executor is not installed' }}
      const code = [request.prelude, request.code].filter(Boolean).join('\n')
      const worker = new Worker(new URL('../../../../samples/programmatic-tools/program-worker-async.mjs', import.meta.url), {
        workerData: { code: code, limits, quickjsEntry, catalog: request.catalog },
        env: {}, stdout: true, stderr: true,
        resourceLimits: { maxOldGenerationSizeMb: limits.workerHeapMb, maxYoungGenerationSizeMb: 16 },
      })
      let settled = false
      const observe = (kind: keyof ProgramToolObserver) => {
        try { options.observer?.[kind]?.() } catch { /* diagnostic observers do not own worker lifecycle */ }
      }
      const exited = new Promise<void>(resolve => worker.once('exit', () => { observe('workerExited'); resolve() }))
      try {
        observe('workerStarted')
        return await new Promise<CodeModeRunResult>((settle) => {
          const finish = (outcome: () => void) => { if (!settled) { settled = true; outcome() } }
          const fail = (code: string, message: string) => finish(() => settle({ logs: [], error: { code, message } }))
          const stopClock = startWallClock(limits.wallMs, () => fail('PROGRAM_DEADLINE', `the program exceeded ${String(limits.wallMs)}ms`), options.wait)
          const abort = () => fail('TOOL_ABORTED', 'the program was cancelled')
          if (request.signal.aborted) abort()
          request.signal.addEventListener('abort', abort, { once: true })
          const cleanup = () => { stopClock(); request.signal.removeEventListener('abort', abort) }
          worker.on('message', (message: { type: string; id?: number; tool?: string; args?: never; retain?: boolean; handle?: string; value?: unknown; code?: string; message?: string }) => {
            try {
              if (settled) return
              if (message.type === 'call' && message.id !== undefined) {
                const id = message.id
                void port.call(String(message.tool), message.args ?? {}, { retain: message.retain === true }).then(result => {
                  if (settled) return
                  worker.postMessage(result.ok
                    ? { id, ok: true, body: { value: result.value, schema: result.schema,
                      ...result.handle === undefined ? {} : { handle: result.handle },
                      ...result.retainRefused === undefined ? {} : { retainRefused: result.retainRefused } } }
                    : { id, ok: false, code: result.code, message: result.message })
                }, () => { if (!settled) worker.postMessage({ id, ok: false, code: 'PROGRAM_CLOSED', message: 'the host refused the call' }) })
                return
              }
              if (message.type === 'load' && message.id !== undefined) {
                const loaded = port.load(String(message.handle))
                worker.postMessage(loaded.ok
                  ? { id: message.id, ok: true, body: { value: loaded.value, schema: loaded.schema, provenance: loaded.provenance } }
                  : { id: message.id, ok: false, code: loaded.code, message: loaded.message })
                return
              }
              if (message.type === 'result') { cleanup(); finish(() => settle({ logs: [], result: message.value as JsonValue })); return }
              if (message.type === 'error') { cleanup(); fail(String(message.code), String(message.message)) }
            } catch {
              cleanup()
              fail('EXECUTOR_FAILED', 'the host could not process the program request')
            }
          })
          worker.once('error', error => { cleanup(); fail('EXECUTOR_FAILED', error instanceof Error ? error.message.slice(0, 256) : 'executor failed') })
          worker.once('exit', code => { cleanup(); fail('EXECUTOR_EXITED', `the executor exited with code ${String(code)}`) })
        })
      } finally {
        settled = true
        await worker.terminate()
        await exited
      }
    },
  }
}
