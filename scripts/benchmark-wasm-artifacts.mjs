import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { basename, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { gzipSync } from 'node:zlib'
import { runtimePackages } from './rust-build/common.mts'

const script = fileURLToPath(import.meta.url)
const directories = root => runtimePackages.map(({ slug, wasmStage }) => [slug, resolve(root, basename(wasmStage))])

async function sample(target) {
  const start = performance.now()
  let linearMemoryBytes = 0
  let codeCompileMs = 0
  for (const [, directory] of directories(target)) {
    const bytes = readFileSync(resolve(directory, 'sdk_bg.wasm'))
    const binding = await import(pathToFileURL(resolve(directory, 'sdk.js')))
    const compileStart = performance.now()
    const module = new WebAssembly.Module(bytes)
    codeCompileMs += performance.now() - compileStart
    const { memory } = binding.initSync({ module })
    linearMemoryBytes += memory.buffer.byteLength
  }
  return { codeCompileMs, allModuleStartupMs: performance.now() - start, linearMemoryBytes }
}

async function sampleLegacyDecoder(core) {
  Object.defineProperty(Uint8Array, 'fromBase64', { value: undefined })
  const atob = globalThis.atob
  const expected = readFileSync(resolve(core, 'dist-edge/sdk_bg.wasm'))
  let start, heapStart, measured
  globalThis.atob = input => {
    globalThis.gc()
    heapStart = process.memoryUsage().heapUsed
    start = performance.now()
    return atob(input)
  }
  WebAssembly.Module = new Proxy(WebAssembly.Module, {
    construct(Module, [bytes]) {
      const decodeMs = performance.now() - start
      const decodeHeapGrowthBytes = process.memoryUsage().heapUsed - heapStart
      assert.deepEqual(Buffer.from(bytes), expected)
      measured = { decodeMs, decodeHeapGrowthBytes, decodedBytes: bytes.length }
      return new Module(bytes)
    },
  })
  await import(pathToFileURL(resolve(core, 'dist-web/runtime.js')))
  const marker = await import(pathToFileURL(resolve(core, 'dist/internal/rust-runtime/index.js')))
  assert.equal(marker.rustRuntimeBackend(), 'wasm')
  assert(measured, 'Expected the loader to use atob')
  return measured
}

function sizes(target) {
  return Object.fromEntries(directories(target).map(([slug, directory]) => {
    const bytes = readFileSync(resolve(directory, 'sdk_bg.wasm'))
    return [slug, { rawBytes: bytes.length, gzipBytes: gzipSync(bytes).length }]
  }))
}

function medians(rows) {
  return Object.fromEntries(Object.keys(rows[0]).map(field => {
    const sorted = rows.map(row => row[field]).sort((left, right) => left - right)
    const lower = sorted[Math.floor((sorted.length - 1) / 2)]
    const upper = sorted[Math.floor(sorted.length / 2)]
    return [field, (lower + upper) / 2]
  }))
}

function compare(targets, repetitions, legacy) {
  const flags = legacy ? ['--expose-gc', script, '--sample-legacy'] : [script, '--sample']
  const rows = targets.map(() => [])
  for (let index = 0; index < repetitions; index++) {
    for (let offset = 0; offset < targets.length; offset++) {
      const targetIndex = (index + offset) % targets.length
      const result = execFileSync(process.execPath, [...flags, targets[targetIndex]], { encoding: 'utf8' })
      rows[targetIndex].push(JSON.parse(result))
    }
  }
  return targets.map((target, index) => ({
    target, ...(legacy ? {} : { packages: sizes(target) }), median: medians(rows[index]), samples: rows[index],
  }))
}

async function main(args) {
  if (args[0] === '--sample') return sample(args[1])
  if (args[0] === '--sample-legacy') return sampleLegacyDecoder(args[1])
  const legacy = args[0] === '--legacy-decoder'
  const [first, second, repetitionsArg = '21'] = legacy ? args.slice(1) : args
  const repetitions = Number(repetitionsArg)
  assert(first && second && Number.isSafeInteger(repetitions) && repetitions > 0,
    'Usage: node scripts/benchmark-wasm-artifacts.mjs [--legacy-decoder] BASELINE_DIR CANDIDATE_DIR [REPETITIONS]')
  const builds = compare([first, second], repetitions, legacy)
  return { node: process.version, platform: process.platform, arch: process.arch, builds }
}

console.log(JSON.stringify(await main(process.argv.slice(2)), null, 2))
