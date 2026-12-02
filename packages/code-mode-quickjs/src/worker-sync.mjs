// SP-01 research executor: one QuickJS/WASM guest per program, inside a Node worker.
// The worker owns isolation and resource limits only. Every authority decision
// (allowlist, budget, program cap, policy, approval) is the host port's.
import { parentPort, receiveMessageOnPort, workerData } from 'node:worker_threads'
import { GUEST_JSON_PRELUDE, encodeGuestProjection, programErrorCode, projectionFailureCode } from './guest-json.mjs'

import { installConsole, CONSOLE_PRELUDE } from './console.mjs'

const LIMITS = workerData.limits
const QUICKJS = workerData.quickjsEntry
const valid = n => Number.isSafeInteger(n) && n > 0
if (typeof workerData.code !== 'string' || Buffer.byteLength(workerData.code) > LIMITS.maxSourceBytes ||
    !valid(LIMITS.cpuMs) || !valid(LIMITS.heapBytes) || !valid(LIMITS.maxReplyBytes) ||
    !valid(LIMITS.maxProjectionBytes) || !valid(LIMITS.maxSourceBytes) || typeof QUICKJS !== 'string') {
  throw new Error('INVALID_EXECUTOR_CONFIG')
}
const { getQuickJS } = await import(QUICKJS)
const vm = (await getQuickJS()).newContext()
// Guest CPU budget. Time spent waiting for the host to run a tool is not guest
// CPU, so it extends the deadline; the host's wall-clock timer still bounds it all.
let deadline = Date.now() + LIMITS.cpuMs
vm.runtime.setMemoryLimit(LIMITS.heapBytes)
vm.runtime.setMaxStackSize(256 * 1024)
vm.runtime.setInterruptHandler(() => Date.now() > deadline)

// Lossless JSON only: undefined, functions, symbols and non-finite numbers are
// refused rather than silently dropped or turned into null.
const encode = value => {
  const encoded = JSON.stringify(value, (_key, item) => {
    if (item === undefined || typeof item === 'function' || typeof item === 'symbol' ||
        (typeof item === 'number' && !Number.isFinite(item))) throw new Error('NON_JSON_VALUE')
    return item
  })
  if (typeof encoded !== 'string') throw new Error('NON_JSON_VALUE')
  return encoded
}

let projecting = false
let sequence = 0
// Block only this worker, keeping the child bridge synchronous even when
// QuickJS is running an async arrow's continuation. Load the sequence before
// receiving so a reply posted between receive and wait cannot lose its wakeup.
function ask(message) {
  if (projecting) throw new Error('PROGRAM_CLOSED: result projection has started')
  const id = ++sequence
  const wake = workerData.wake
  parentPort.postMessage({ ...message, id })
  for (;;) {
    const generation = Atomics.load(wake, 0)
    const reply = receiveMessageOnPort(parentPort)
    if (reply?.message.id === id) return reply.message
    if (!reply) Atomics.wait(wake, 0, generation)
  }
}

const reply = message => {
  const waitStarted = Date.now()
  const answer = ask(message)
  deadline += Date.now() - waitStarted
  if (!answer.ok) throw new Error(`${answer.code}: ${answer.message}`)
  const encoded = encode(answer.body)
  if (Buffer.byteLength(encoded) > LIMITS.maxReplyBytes) throw new Error('PROGRAM_REPLY_TOO_LARGE')
  return vm.newString(encoded)
}

const callTool = vm.newFunction('__callTool', (name, args, retain) => {
  const tool = vm.getString(name)
  const argument = vm.getString(args)
  if (Buffer.byteLength(argument) > LIMITS.maxReplyBytes) throw new Error('PROGRAM_INVALID_ARGUMENTS')
  return reply({ type: 'call', tool, args: JSON.parse(argument), retain: vm.dump(retain) === true })
})
const loadResult = vm.newFunction('__loadResult',
  handle => reply({ type: 'load', handle: vm.getString(handle) }))
vm.setProp(vm.global, '__callTool', callTool); callTool.dispose()
vm.setProp(vm.global, '__loadResult', loadResult); loadResult.dispose()
const catalog = vm.newString(encode(workerData.catalog))
vm.setProp(vm.global, '__catalog', catalog); catalog.dispose()

installConsole(vm, parentPort, LIMITS.maxLogBytes, workerData.dropped)
const prelude = `
${CONSOLE_PRELUDE}
${GUEST_JSON_PRELUDE}
const TOOLS = JSON.parse(__catalog);
// Only string names are tools; 'then' stays undefined so the namespace is never mistaken for a promise.
const tools = new Proxy(Object.create(null), {
  get: (_, name) => typeof name === 'string' && name !== 'then' ? args => callTool(name, args) : undefined,
});
function callToolResult(name, args, options) {
  const encoded = __encodeArguments(args === undefined ? {} : args);
  return JSON.parse(__callTool(String(name), encoded, !!(options && options.retain)));
}
function callTool(name, args) { return callToolResult(name, args).value; }
function loadResult(handle) { return JSON.parse(__loadResult(String(handle))).value; }
`
const fail = (code, message) => parentPort.postMessage({
  type: 'error', code, message: String(message).slice(0, 512),
})

function failWith(handle, setup) {
  const error = vm.dump(handle)
  handle.dispose()
  fail(setup ? 'PRELUDE_FAILED' : programErrorCode(error), error?.message ?? error)
}

function report(value) {
  projecting = true
  const encoded = encodeGuestProjection(vm, value, LIMITS.maxProjectionBytes)
  if (Buffer.byteLength(encoded) > LIMITS.maxProjectionBytes) {
    fail('PROGRAM_PROJECTION_TOO_LARGE', `result exceeds ${LIMITS.maxProjectionBytes} bytes`)
  } else parentPort.postMessage({ type: 'result', value: JSON.parse(encoded) })
}

function evaluate(source, setup) {
  const evaluated = vm.evalCode(source, setup ? 'prelude.js' : 'program.js', { type: 'global' })
  if (evaluated.error) { failWith(evaluated.error, setup); return false }
  try {
    const jobs = vm.runtime.executePendingJobs()
    if (jobs.error) { failWith(jobs.error, setup); return false }
    jobs.dispose()
    const state = vm.getPromiseState(evaluated.value)
    if (state.type === 'rejected') { failWith(state.error, setup); return false }
    if (state.type === 'pending') {
      fail(setup ? 'PRELUDE_FAILED' : 'PROGRAM_PENDING', 'waiting on a promise nothing will settle')
      return false
    }
    try { if (!setup) report(state.value) }
    finally { if (state.value !== evaluated.value) state.value.dispose() }
    return true
  } finally { evaluated.value.dispose() }
}

try {
  if (evaluate(prelude, true) && evaluate(workerData.prelude ?? '', true)) {
    evaluate(`(function program() {\n${workerData.code}\n})()`, false)
  }
} catch (error) {
  fail(projectionFailureCode(error), error instanceof Error ? error.message : 'guest failure')
} finally {
  vm.dispose()
  parentPort.close()
}
