import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const baseline = '50bf1500f0144602574e32d6882fc44b44488040'
const source = 'packages/core/src/agent/history/normalize.ts'
const [backend, glue, binary] = process.argv.slice(2)
const load = path => import(pathToFileURL(resolve(root, path)))

async function original(directory) {
  const code = execFileSync('git', ['show', `${baseline}:${source}`], { cwd: root, encoding: 'utf8' })
  const adapted = code.replace(/from '([.][^']+)'/g, (_, path) =>
    `from '${pathToFileURL(resolve(root, dirname(source), path)).href}'`)
  const path = join(directory, 'normalization.ts')
  writeFileSync(path, adapted)
  return load(path)
}

async function activate() {
  const { installRustRuntime, rustRuntimeBackend } = await load('packages/core/src/internal/rust-runtime/index.ts')
  assert(glue, 'Native addon or WASM glue path required')
  if (backend === 'native') {
    installRustRuntime('native', createRequire(import.meta.url)(resolve(root, glue)))
  } else {
    assert(backend === 'wasm' && binary, 'Pass wasm, glue and binary paths')
    const binding = await load(glue)
    await binding.default({ module_or_path: readFileSync(resolve(root, binary)) })
    installRustRuntime('wasm', binding)
  }
  assert.equal(rustRuntimeBackend(), backend)
}

async function createFixtures() {
  const { History } = await load('packages/core/src/agent/history/history.ts')
  const { createMessage, createTextMessage, createToolResultMessage } = await load('packages/core/src/message/index.ts')
  const accepted = createTextMessage('Continue the original request.')
  const ordinary = new History()
  const large = new History()
  const textOnly = new History()
  appendRows(ordinary, 64, { createMessage, createTextMessage, createToolResultMessage })
  appendRows(large, 8_000, { createMessage, createTextMessage, createToolResultMessage })
  const textRows = Array.from({ length: 4_000 }, (_, index) => ({
    event: { kind: 'user', message: { ...accepted, id: `only-text-${index}` } },
  }))
  textOnly.appendBatch(textRows)
  return { ordinary: [ordinary.messages(), 2_000], large: [large.messages(), 10], textOnly: [textOnly.messages(), 200] }
}

function appendRows(history, count, create) {
  const writes = []
  for (let index = 0; index < count; index++) {
    const callId = `tool-${index}`
    writes.push({ event: { kind: 'user', message: create.createTextMessage(`progress ${index}`) } })
    const receipt = create.createToolResultMessage({
      callId, isError: false, content: [{ type: 'text', text: 'offline tool result' }],
    })
    if (index % 11 === 0) writes.push({ event: { kind: 'user', message: receipt } })
    const assistant = create.createMessage({
      role: 'assistant', source: { kind: 'model', provider: 'fixture', model: 'offline' },
      content: [{ type: 'tool-call', id: callId, name: 'lookup', arguments: '{}' }],
    })
    writes.push({ event: { kind: 'assistant', message: assistant } })
    if (index % 11 !== 0 && index % 13 !== 0) writes.push({ event: { kind: 'user', message: receipt } })
  }
  history.appendBatch(writes)
}

function time(normalize, messages, loops, expected) {
  globalThis.gc()
  const start = performance.now()
  let normalized
  for (let iteration = 0; iteration < loops; iteration++) normalized = normalize(messages)
  const elapsed = performance.now() - start
  assert.deepEqual(normalized, expected)
  return elapsed
}

function compare(original, current, messages, loops) {
  const expected = original(messages)
  assert.deepEqual(current(messages), expected)
  time(original, messages, loops, expected)
  time(current, messages, loops, expected)
  const samples = []
  const before = []
  for (let round = 0; round < 5; round++) {
    if (round % 2 === 0) {
      before.push(time(original, messages, loops, expected))
      samples.push(time(current, messages, loops, expected))
    } else {
      samples.push(time(current, messages, loops, expected))
      before.push(time(original, messages, loops, expected))
    }
  }
  const median = values => values.toSorted((left, right) => left - right)[2]
  const pairedRatio = median(samples.map((ms, index) => ms / before[index]))
  const synthetic = expected.filter(message => message.id.startsWith('synthetic-tool-result:')).length
  return {
    messages: messages.length, output: expected.length, synthetic, loops,
    samples, before, pairedRatio, median: median(samples), baselineMedian: median(before),
  }
}

async function main() {
  assert(globalThis.gc, 'Run Node with --expose-gc')
  const directory = mkdtempSync(join(tmpdir(), 'sdk-history-tool-pairing-'))
  try {
    const archived = (await original(directory)).normalizeToolPairing
    await activate()
    const current = (await load(source)).normalizeToolPairing
    const fixtures = await createFixtures()
    const results = Object.fromEntries(Object.entries(fixtures).map(([key, [messages, loops]]) => [
      key, compare(archived, current, messages, loops),
    ]))
    console.log(JSON.stringify({ backend, baseline, node: process.version, results }))
  } finally {
    rmSync(directory, { recursive: true, force: true })
  }
}

await main()
