import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { writeSync } from 'node:fs'
import { getHeapStatistics } from 'node:v8'
import { cases, programTurn, stableOutput, canonicalJson, engineFor, engineStarts } from '../p1-agent-ab.mts'
import { collect, install, now, factory, turn } from './common.mjs'

export const plans = {
  ...cases,
  'program-mixed': {
    create: sdk => programTurn(sdk, ({ row }) => row % 2 ? Promise.resolve({ row }) : { row }),
    iterations: 12,
  },
  'program-minimal': { create: sdk => programTurn(sdk, args => args), iterations: 12 },
}

export async function cold(lane) {
  const start = now()
  const sdk = await install(lane)
  const imported = now()
  const create = factory(sdk)
  await turn(create)
  const first = now()
  await turn(create)
  return { importMs: imported - start, firstMs: first - imported, coldMs: first - start, secondMs: now() - first }
}

function countImports() {
  let calls = 0
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(target, args) {
      for (const mod of Object.values(args[1])) {
        for (const [key, fn] of Object.entries(mod)) {
          if (typeof fn === 'function') mod[key] = (...values) => { calls++; return fn(...values) }
        }
      }
      return Reflect.construct(target, args)
    },
  })
  return () => calls
}

export async function p1(lane, name, count) {
  const counter = count > 0 && lane === 'wasm' ? countImports() : undefined
  const sdk = await install(lane)
  const { create, iterations } = plans[name]
  const job = create(sdk)
  const engine = engineFor(name)
  const starts = engineStarts[engine]
  const reference = await job.measure()
  if (engine && lane !== 'typescript') assert.equal(engineStarts[engine] - starts, 1)
  job.check(reference)
  const expected = stableOutput(name, reference)
  const digest = createHash('sha256').update(canonicalJson(expected)).digest('hex')
  if (count === -1) {
    // Enclose complete GC intervals. Trace runs are never timed.
    for (let i = 0; i < 4; i++) await job.measure()
    global.gc()
    writeSync(1, 'ARCH16_BEGIN\n')
    const operations = Math.min(iterations, 20)
    let result
    for (let i = 0; i < operations; i++) result = await job.measure()
    global.gc()
    writeSync(1, 'ARCH16_END\n')
    job.check(result)
    assert.deepEqual(stableOutput(name, result), expected)
    return { digest, operations }
  }
  if (count) {
    const initial = counter?.()
    for (let i = 0; i < count; i++) job.check(await job.measure())
    return { digest, imports: counter ? (counter() - initial) / count : null }
  }
  const warmups = Math.max(8, Math.ceil(iterations / 2))
  for (let i = 0; i < warmups; i++) await job.measure()
  const warm = await collect()
  const samples = []
  for (let round = 0; round < 5; round++) {
    global.gc()
    const bytes = getHeapStatistics().used_heap_size
    const cpu = process.threadCpuUsage()
    const t = now()
    let result
    for (let i = 0; i < iterations; i++) result = await job.measure()
    const ms = (now() - t) / iterations
    const { user, system } = process.threadCpuUsage(cpu)
    const netHeap = (getHeapStatistics().used_heap_size - bytes) / iterations
    samples.push({ ms, cpu: (user + system) / iterations, netHeap })
    job.check(result)
    assert.deepEqual(stableOutput(name, result), expected)
  }
  return { warmups, iterations, digest, warm, end: await collect(), samples }
}
