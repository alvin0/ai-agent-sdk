import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { DEFAULT_CODE_MODE_LIMITS, type CodeModeBridge, type CodeModeLimits } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'quickjs.json')
interface Case {
  code: string
  prelude?: string
  limits?: Partial<CodeModeLimits>
  abort?: boolean
  maxReplyBytes?: number
}
const programs: readonly Case[] = [
  { code: 'return [twice(8), typeof process, typeof fetch, typeof require, typeof global]',
    prelude: 'function twice(n) { return 2 * n }' },
  { code: 'let n = 3\n++n' },
  { code: 'console.warn("a", 2); console.log("é", {}); console.error("bye"); return false',
    limits: { maxLogBytes: 11 } },
  { code: 'throw new Error("guest failure")' },
  { code: 'return 1', prelude: 'throw new Error("setup")' },
  { code: 'return {bad: NaN}' },
  { code: 'return undefined' },
  { code: 'return "oversize"', limits: { maxResultBytes: 4 } },
  { code: 'import("no-module")' },
  { code: 'return new Promise(() => {})' },
  { code: 'return 1', abort: true },
  { code: 'while (true) {}', limits: { cpuMs: 100 } },
  { code: 'while (true) {}', limits: { wallMs: 10 } },
  { code: 'return new ArrayBuffer(8388608).byteLength', limits: { memoryBytes: 2 * 1024 * 1024 } },
  { code: 'async () => Promise.all([tools.echo({n:1}),tools.echo({n:2})])' },
  { code: 'async () => { const saved = await callToolResult("echo", {n:5}, {retain:true}); ' +
    'return [saved.value, await loadResult(saved.handle)] }' },
  { code: 'async () => await tools.echo({n:42})', maxReplyBytes: 15 },
  { code: 'return tools.echo({n:6})' },
  { code: 'return (await tools.echo({n:7})).n' },
  { code: 'throw Object.assign(new Error("guest"), {code:"PROGRAM_DEADLINE"})' },
  { code: 'return "ééé"', limits: { maxResultBytes: 6 } },
  { code: 'return "text"', limits: { maxSourceBytes: 2 } },
  { code: 'return ({ get field() { console.log("should stay silent"); return 5 } })' },
  { code: 'const held = []; for (;;) held.push(new ArrayBuffer(65536))', limits: { memoryBytes: 2097152 } },
  { code: 'function dive() { return 1 + dive() } return dive()' },
  { code: 'return /^(a+)+$/.test("a".repeat(35) + "!")', limits: { cpuMs: 100, wallMs: 2000 } },
  { code: 'return [typeof std, typeof os, typeof module, typeof exports, typeof XMLHttpRequest, ' +
    'typeof Deno, typeof WebAssembly, typeof importScripts, typeof globalThis.Worker, typeof globalThis.Buffer]' },
  { code: 'throw new RangeError("Maximum call stack size exceeded")' },
]

function bridge(calls: unknown[]): CodeModeBridge {
  return {
    async call(name, args, options) {
      calls.push([name, args, options?.retain])
      return { ok: true, value: args, schema: 'unchecked', ...options?.retain ? { handle: 'saved' } : {} }
    },
    load(handle) {
      calls.push(['load', handle === 'saved'])
      return { ok: true, value: { n: 5 }, schema: 'unchecked',
        provenance: { callId: 'child', toolName: 'echo', parentCallId: 'program', storedAt: 5 } }
    },
  }
}

async function execute(mode: 'async' | 'sync', input: Case) {
  const controller = new AbortController()
  if (input.abort) controller.abort('stop')
  const calls: unknown[] = []
  const executor = createQuickJsCodeExecutor({
    mode,
    ...(input.maxReplyBytes ? { maxReplyBytes: input.maxReplyBytes } : {}),
    observer: {
      workerStarted() { calls.push('start'); throw new Error('ignored') },
      workerExited() { calls.push('exit') },
    },
  })
  const request = {
    code: input.code, signal: controller.signal, catalog: [],
    ...(input.prelude ? { prelude: input.prelude } : {}),
    limits: { ...DEFAULT_CODE_MODE_LIMITS, ...input.limits },
  }
  return { mode, input, output: await executor.execute(request, bridge(calls)), calls }
}

it('records guest values, tool ordering, deadlines, cancellation, projection and heap bounds', async () => {
  const report = []
  for (const mode of ['async', 'sync'] as const) {
    for (const input of programs) report.push(await execute(mode, input))
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
}, 30000)

const deadlines = join(dirname(fixture), 'quickjs_deadlines.json')

async function stalled(mode: 'sync' | 'async', method: 'indexOf' | 'replaceAll', cancel: boolean) {
  const calls: unknown[] = []
  const controller = new AbortController()
  const search = "'a'.repeat(1<<23)." + method + "('a'.repeat(1<<22)+'b'" + (method === 'indexOf' ? ')' : ",'')")
  const code = 'console.log("entered"); console.warn("over limit"); return ' + search
  const executor = createQuickJsCodeExecutor({
    mode, observer: {
      workerStarted() { calls.push('start') },
      workerExited() { calls.push('exit') },
    },
  })
  const limits = { ...DEFAULT_CODE_MODE_LIMITS, memoryBytes: 64 * 1024 * 1024, wallMs: 300, maxLogBytes: 10 }
  const timer = cancel ? setTimeout(() => controller.abort('stop'), 200) : undefined
  try {
    const output = await executor.execute({ code, limits, signal: controller.signal, catalog: [] }, bridge(calls))
    return { mode, method, cancel, code, limits, output, calls }
  } finally { clearTimeout(timer) }
}

it('settles a native search at the deadline or on cancellation and retains the earlier console', async () => {
  const report = []
  for (const mode of ['async', 'sync'] as const) {
    for (const method of ['indexOf', 'replaceAll'] as const) {
      for (const cancel of [false, true]) report.push(await stalled(mode, method, cancel))
    }
  }
  expect(report).toEqual(JSON.parse(readFileSync(deadlines, 'utf8')))
}, 15000)
