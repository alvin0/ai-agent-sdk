import { expect, it } from 'vitest'
import {
  DEFAULT_CODE_MODE_LIMITS, type CodeModeBridge, type CodeModeRequest,
} from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import recording from '../fixtures/parity/code-mode/quickjs-worker.json'

it.each(recording)('replays $mode QuickJS worker and bridge behavior', async fixture => {
  if (fixture.mode !== 'async' && fixture.mode !== 'sync') throw new Error('Invalid QuickJS fixture mode')
  const { mode } = fixture
  const calls: unknown[] = []
  const create = (quickjsEntry?: string) => createQuickJsCodeExecutor({
    mode,
    ...(quickjsEntry === undefined ? {} : { quickjsEntry }),
    observer: {
      workerStarted() { calls.push('start') },
      workerExited() { calls.push('exit') },
    },
  })
  const bridge: CodeModeBridge = {
    async call(tool, args, options) {
      calls.push({ tool, args, options })
      return { ok: true, value: args, schema: 'unchecked' }
    },
    load(handle) {
      calls.push({ handle })
      return { ok: false, code: 'GONE', message: 'not retained' }
    },
  }
  const catalog: CodeModeRequest['catalog'] = [
    { name: 'echo', description: 'echo', parameters: { type: 'object' }, output: 'unknown' },
  ]
  const signal = new AbortController().signal
  const request = (code: string, limits = DEFAULT_CODE_MODE_LIMITS, currentSignal = signal): CodeModeRequest =>
    ({ code, catalog, limits, signal: currentSignal })
  const prefix = mode === 'sync' ? '' : 'await '
  const executor = create()
  const result = await executor.execute(request(`console.log('ready'); return ${prefix}callTool('echo', {value: 7})`), bridge)
  const oversized = await executor.execute(request('return 123', { ...DEFAULT_CODE_MODE_LIMITS, maxSourceBytes: 4 }), bridge)
  const unavailable = await create('/nonexistent-g4/quickjs.mjs').execute(request('return 1'), bridge)
  const cancelled = new AbortController()
  cancelled.abort('stop')
  const aborted = await executor.execute(request('return 1', DEFAULT_CODE_MODE_LIMITS, cancelled.signal), bridge)
  expect({ mode, id: executor.id, callStyle: executor.callStyle, result, oversized, unavailable, aborted, calls }).toEqual(fixture)
})
