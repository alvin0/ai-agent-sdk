import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { readFileSync, writeFileSync } from 'node:fs'
import { DEFAULT_CODE_MODE_LIMITS } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { median } from '../../evaluation/bundle-statistics.ts'

export async function overhead(dir: string) {
  const require = createRequire(import.meta.url)
  const entry = createRequire(require.resolve('@alvin0/ai-agent-sdk-code-mode-quickjs')).resolve('quickjs-emscripten')
  const sample = join(dir, 'worker-heap.jsonl'),
    wrapper = join(dir, 'probe.mjs')
  writeFileSync(
    wrapper,
    `import {getQuickJS as init} from ${JSON.stringify(pathToFileURL(entry).href)};
import {appendFileSync} from 'node:fs';
export async function getQuickJS(){const q=await init();
appendFileSync(${JSON.stringify(sample)},JSON.stringify(process.memoryUsage().heapUsed)+'\\n');return q}`,
  )
  const executor = createQuickJsCodeExecutor({ quickjsEntry: wrapper })
  const starts: number[] = [],
    hops: number[] = []
  for (let repeat = 0; repeat < 7; repeat++) {
    const times: number[] = [],
      start = performance.now()
    const result = await executor.execute(
      {
        code: 'for(let i=0;i<32;i++) await callTool("noop",{});return 32',
        catalog: [],
        limits: DEFAULT_CODE_MODE_LIMITS,
        signal: AbortSignal.timeout(10000),
      },
      {
        async call() {
          times.push(performance.now())
          return { ok: true, value: null, schema: 'unchecked' }
        },
        load() {
          throw Error('unexpected load')
        },
      },
    )
    assert.equal(result.result, 32, JSON.stringify(result))
    starts.push(times[0]! - start)
    hops.push((times.at(-1)! - times[0]!) / 31)
  }
  const heap = readFileSync(sample, 'utf8').trim().split('\n').map(Number)
  assert.equal(heap.length, starts.length)
  return {
    samples: starts.length,
    callsPerSample: 32,
    startToFirstChildMs: median(starts),
    perChildBridgeMs: median(hops),
    workerV8HeapAfterWasmInitBytes: median(heap),
  }
}
