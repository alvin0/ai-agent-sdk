import { expect, it } from 'vitest'
import { workerSummary } from '../../scripts/rust-build/worker-report.mts'

it('exposes only bounded stack and heap diagnostics from a fatal worker report', () => {
  const summary = workerSummary({
    header: { trigger: 'FatalError', commandLine: ['--argument=private'], cwd: '/home/private' },
    environmentVariables: { PRIVATE: 'private' },
    javascriptStack: { message: 'private', stack: [
      '    at step (/home/private/project/run.ts:42:3)',
      '    at /Users/private/worker.js:2:4',
      '    at unsafe (--argument=private)',
      ...Array<string>(17).fill('    at next (worker.js:1:2)'), '    at private (extra.js:1:2)',
    ] },
    nativeStack: [
      { pc: '0x7f12', symbol: 'node::Report(int) [/home/private/node]' },
      ...Array<object>(19).fill({ symbol: 'v8::Run()' }), { symbol: 'private' },
    ],
    javascriptHeap: { totalMemory: 400, usedMemory: 100, externalMemory: 50, other: 'private' },
  })
  expect(summary).toContain('FatalError')
  expect(summary).toContain('step (run.ts:42:3)')
  expect(summary).toContain('worker.js:2:4')
  expect(summary).toContain('node::Report')
  expect(summary).toContain('usedMemory=100')
  expect(summary).toContain('externalMemory=50')
  expect(summary).not.toContain('private')
})
