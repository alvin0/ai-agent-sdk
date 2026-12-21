import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import { verifyWorkerBundle } from './contracts/worker-bundle.mts'
import { runLocalWorker } from './contracts/worker-runtime.mts'

const root = resolve(import.meta.dirname, '..')
const wrangler = join(root, 'node_modules/wrangler/bin/wrangler.js')
const target = join(root, 'target')
mkdirSync(target, { recursive: true })
const fixture = mkdtempSync(join(target, 'team-memory-worker-'))
try {
  const sample = relative(fixture, join(root, 'samples/multi-agent-offline/memory.ts')).replaceAll('\\', '/')
  const board = relative(fixture, join(root, 'samples/multi-agent-offline/board.ts')).replaceAll('\\', '/')
  writeFileSync(join(fixture, 'worker.mjs'), [
    'import { sharedMemoryExample } from ' + JSON.stringify(sample),
    'import { boardExample } from ' + JSON.stringify(board),
    'export default { async fetch() { return Response.json([await sharedMemoryExample(), await boardExample()]) } }',
  ].join('\n'))
  writeFileSync(join(fixture, 'wrangler.jsonc'), JSON.stringify({
    name: 'sdk-team-memory-check', main: 'worker.mjs', compatibility_date: '2026-09-02',
    compatibility_flags: ['enable_request_signal'], send_metrics: false,
  }))
  verifyWorkerBundle(wrangler, fixture)
  assert.deepEqual(await runLocalWorker(wrangler, fixture), [
    'Latency fell to 40 ms.', '/root/audit reported The cache hit rate rose from 60% to 91%.',
  ])
  console.log('Shared memory and board passed in a local WASM worker')
} finally {
  rmSync(fixture, { recursive: true, force: true })
}
