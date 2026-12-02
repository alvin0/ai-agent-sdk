// Async program executor (v2): one QuickJS/WASM guest per program, inside a Node worker.
// No asyncify. callTool returns a guest Promise that the host settles; the event loop
// here runs QuickJS jobs until the program's promise settles. Children are queued so
// the host port only ever sees one in flight. Every authority decision stays with
// the host port, exactly as in the synchronous executor.
import { parentPort, workerData } from 'node:worker_threads'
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
const QuickJS = await getQuickJS()
const runtime = QuickJS.newRuntime()
runtime.setMemoryLimit(LIMITS.heapBytes)
runtime.setMaxStackSize(256 * 1024)
const vm = runtime.newContext()

// Guest CPU: only time spent inside QuickJS counts; waiting for the host does not.
let cpuUsed = 0
let segmentStart = 0
runtime.setInterruptHandler(() => cpuUsed + (Date.now() - segmentStart) > LIMITS.cpuMs)
const inGuest = work => {
  segmentStart = Date.now()
  try { return work() } finally { cpuUsed += Date.now() - segmentStart }
}

const encode = value => {
  const encoded = JSON.stringify(value, (_key, item) => {
    if (item === undefined || typeof item === 'function' || typeof item === 'symbol' ||
        (typeof item === 'number' && !Number.isFinite(item))) throw new Error('NON_JSON_VALUE')
    return item
  })
  if (typeof encoded !== 'string') throw new Error('NON_JSON_VALUE')
  return encoded
}

// Host requests: queued, one in flight, each settling one guest promise.
const queue = []
let inFlight
let projecting = false
let sequence = 0
const replies = new Map()
parentPort.on('message', event => {
  if (inFlight === undefined || event?.id !== inFlight.id) return // stale or foreign reply
  replies.set(event.id, event)
  wake?.()
})
let wake
const nextEvent = () => new Promise(resolve => { wake = () => { wake = undefined; resolve() } })

function enqueue(message) {
  if (projecting) throw new Error('PROGRAM_CLOSED: result projection has started')
  const deferred = vm.newPromise()
  queue.push({ message, deferred })
  return deferred.handle
}
function pump() {
  if (inFlight !== undefined || queue.length === 0) return
  const next = queue.shift()
  inFlight = { ...next, id: ++sequence }
  parentPort.postMessage({ ...next.message, id: inFlight.id })
}
function settleInFlight(answer) {
  const { deferred } = inFlight
  inFlight = undefined
  let failure
  let encoded
  if (!answer.ok) failure = `${answer.code}: ${answer.message}`
  else {
    try { encoded = encode(answer.body) } catch { failure = 'NON_JSON_VALUE: the host reply is not lossless JSON' }
    if (encoded !== undefined && Buffer.byteLength(encoded) > LIMITS.maxReplyBytes) {
      failure = 'PROGRAM_REPLY_TOO_LARGE: the reply exceeds the byte limit'
    }
  }
  if (failure === undefined) {
    const value = vm.newString(encoded)
    deferred.resolve(value)
    value.dispose()
  } else {
    const error = vm.newError(failure)
    deferred.reject(error)
    error.dispose()
  }
  deferred.dispose()
}

const callTool = vm.newFunction('__callTool', (name, args, retain) => {
  const tool = vm.getString(name)
  const argument = vm.getString(args)
  if (Buffer.byteLength(argument) > LIMITS.maxReplyBytes) throw new Error('PROGRAM_INVALID_ARGUMENTS')
  return enqueue({ type: 'call', tool, args: JSON.parse(argument), retain: vm.dump(retain) === true })
})
const loadResult = vm.newFunction('__loadResult',
  handle => enqueue({ type: 'load', handle: vm.getString(handle) }))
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
async function callToolResult(name, args, options) {
  const encoded = __encodeArguments(args === undefined ? {} : args);
  return JSON.parse(await __callTool(String(name), encoded, !!(options && options.retain)));
}
async function callTool(name, args) { return (await callToolResult(name, args)).value; }
async function loadResult(handle) { return JSON.parse(await __loadResult(String(handle))).value; }
`

const fail = (code, message) => parentPort.postMessage({
  type: 'error', code, message: String(message).slice(0, 512),
})
const failWith = (handle, setup) => {
  const error = vm.dump(handle); handle.dispose()
  fail(setup ? 'PRELUDE_FAILED' : programErrorCode(error), error?.message ?? error)
}

/** Post the fulfilled program value, or why it cannot be returned. */
function report(state, program) {
  projecting = true
  let encoded
  try { encoded = inGuest(() => encodeGuestProjection(vm, state.value, LIMITS.maxProjectionBytes)) }
  finally { if (state.value !== program) state.value.dispose() }
  if (Buffer.byteLength(encoded) > LIMITS.maxProjectionBytes) {
    fail('PROGRAM_PROJECTION_TOO_LARGE', `result exceeds ${LIMITS.maxProjectionBytes} bytes`)
  } else parentPort.postMessage({ type: 'result', value: JSON.parse(encoded) })
}

function finishValue(state, program, setup) {
  if (!setup) report(state, program)
  else if (state.value !== program) state.value.dispose()
}

/** Drive either the host prelude or the model's program to settlement. */
async function settle(program, setup) {
  for (;;) {
    const jobs = inGuest(() => runtime.executePendingJobs())
    if (jobs.error) { failWith(jobs.error, setup); return false }
    jobs.dispose()
    const state = vm.getPromiseState(program)
    if (state.type === 'fulfilled') {
      finishValue(state, program, setup)
      return true
    }
    if (state.type === 'rejected') { failWith(state.error, setup); return false }
    pump()
    if (inFlight === undefined && !runtime.hasPendingJob()) {
      fail(setup ? 'PRELUDE_FAILED' : 'PROGRAM_PENDING', 'waiting on a promise nothing will settle')
      return false
    }
    await receiveReply()
  }
}

async function receiveReply() {
  if (inFlight !== undefined && !replies.has(inFlight.id)) await nextEvent()
  if (inFlight !== undefined && replies.has(inFlight.id)) {
    const answer = replies.get(inFlight.id)
    replies.delete(inFlight.id)
    inGuest(() => settleInFlight(answer))
  }
}

async function evaluate(source, setup) {
  const evaluated = inGuest(() => vm.evalCode(source, setup ? 'prelude.js' : 'program.js', { type: 'global' }))
  if (evaluated.error) { failWith(evaluated.error, setup); return false }
  try { return await settle(evaluated.value, setup) } finally { evaluated.value.dispose() }
}

try {
  if (await evaluate(prelude, true) && await evaluate(workerData.prelude ?? '', true)) {
    await evaluate(`(async function program() {\n${workerData.code}\n})()`, false)
  }
} catch (error) {
  fail(projectionFailureCode(error), error instanceof Error ? error.message : 'guest failure')
} finally {
  for (const entry of queue) entry.deferred.dispose()
  if (inFlight !== undefined) inFlight.deferred.dispose()
  vm.dispose()
  runtime.dispose()
  parentPort.close()
}
