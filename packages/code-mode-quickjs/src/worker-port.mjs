// Only the worker thread may block. Read the generation before receiving
// so that a reply between receive and wait cannot lose its wakeup.
import { parentPort, receiveMessageOnPort, workerData } from 'node:worker_threads'

const LIMITS = workerData.limits

// Lossless JSON only: undefined, functions, symbols and non-finite numbers are
// refused rather than silently dropped or turned into null.
export const encode = value => {
  const encoded = JSON.stringify(value, (_key, item) => {
    if (item === undefined || typeof item === 'function' || typeof item === 'symbol' ||
        (typeof item === 'number' && !Number.isFinite(item))) throw new Error('NON_JSON_VALUE')
    return item
  })
  if (typeof encoded !== 'string') throw new Error('NON_JSON_VALUE')
  return encoded
}

export function blockingPort(vm, cpu, projecting) {
  let sequence = 0
  function ask(message) {
    if (projecting()) throw new Error('PROGRAM_CLOSED: result projection has started')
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
    const answer = cpu.outside(() => ask(message))
    if (!answer.ok) throw new Error(`${answer.code}: ${answer.message}`)
    const encoded = encode(answer.body)
    if (Buffer.byteLength(encoded) > LIMITS.maxReplyBytes) throw new Error('PROGRAM_REPLY_TOO_LARGE')
    return vm.newString(encoded)
  }

  return { send: reply }
}

function readAnswer(answer) {
  if (!answer.ok) return { failure: `${answer.code}: ${answer.message}` }
  let encoded
  try { encoded = encode(answer.body) } catch {
    return { failure: 'NON_JSON_VALUE: the host reply is not lossless JSON' }
  }
  if (Buffer.byteLength(encoded) > LIMITS.maxReplyBytes) {
    return { failure: 'PROGRAM_REPLY_TOO_LARGE: the reply exceeds the byte limit' }
  }
  return { encoded }
}

function settle(vm, deferred, answer) {
  const { failure, encoded } = readAnswer(answer)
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

export function queuedPort(vm, cpu, projecting) {
  // Host requests: queued, one in flight, each settling one guest promise.
  const queue = []
  let inFlight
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
    if (projecting()) throw new Error('PROGRAM_CLOSED: result projection has started')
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
    settle(vm, deferred, answer)
  }

  async function receiveReply() {
    if (inFlight !== undefined && !replies.has(inFlight.id)) await nextEvent()
    if (inFlight !== undefined && replies.has(inFlight.id)) {
      const answer = replies.get(inFlight.id)
      replies.delete(inFlight.id)
      cpu.run(() => settleInFlight(answer))
    }
  }

  function ready() {
    pump()
    return inFlight !== undefined || vm.runtime.hasPendingJob()
  }
  function dispose() {
    for (const entry of queue) entry.deferred.dispose()
    inFlight?.deferred.dispose()
  }
  return { send: enqueue, ready, receiveReply, dispose }
}
