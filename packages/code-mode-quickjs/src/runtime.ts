import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'
import type { CodeModeExecutor } from '@alvin0/ai-agent-sdk-code-mode'
import { existsSync } from 'node:fs'
import { fileURLToPath as sdkFilePath, pathToFileURL } from 'node:url'
import { Worker } from 'node:worker_threads'
import type { QuickJsCodeExecutorOptions } from './index.ts'

type NodeBridge = (name: string) => { glue?: (operation: string, args: unknown[], effects: object) => unknown }

export function executeQuickJs(options: QuickJsCodeExecutorOptions): CodeModeExecutor {
  const bridge = Reflect.get(ModelAdapter, Symbol.for('@alvin0/ai-agent-sdk/node-package-bridge')) as NodeBridge
    | undefined
  const glue = bridge?.('code-mode-quickjs').glue
  if (!glue) throw new Error('@alvin0/ai-agent-sdk-code-mode-quickjs requires a Rust runtime')
  return glue('quickJsExecutor', [options], {
    Worker, existsSync, fileURLToPath: sdkFilePath, pathToFileURL, base: import.meta.url,
    resolveEntry: () => import.meta.resolve('quickjs-emscripten'),
    get execArgv() { return process.execArgv },
    // Rust already validated and prepared this program. Its QuickJS
    // effect has no result shaping and needs only the worker callback.
    run: (handler: () => Promise<unknown>) => handler(),
  }) as CodeModeExecutor
}
