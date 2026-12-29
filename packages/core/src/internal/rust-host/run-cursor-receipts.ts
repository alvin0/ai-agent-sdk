import { CursorGrant as grant, CursorReceipt as receipt } from "./run-guard-limits.ts"
import type { StreamChunk } from "../../stream/index.ts"
import type { PullTask } from "./run-model-cursor.ts"
import type { Timing } from "./run-model-io.ts"

import { effectReceipt } from "./run-effect-binding.ts"

type Drive = (event: number, current: boolean, type?: string) => number

type Transition = [position: string, action: number]

// Chunk names come from adapters. Bound the memo even for untrusted strings.
// This is a cache capacity, independent of any stream or session limit.
const maxTransitions = 256
const maxKindLength = 64
const edges = new Map<string, Transition>()

function transition(position: string | boolean, event: number, current: boolean, kind?: string) {
  const edge = position + "/" + event + "/" + current
  const key = kind === undefined ? edge : edge + "/" + kind
  const known = edges.get(key)
  if (known) return known
  const result = effectReceipt<Transition>("cursor", position, event, current, kind)
  if (edges.size >= maxTransitions) edges.clear()
  if (kind === undefined || kind.length <= maxKindLength) edges.set(key, result)
  return result
}

export function cursorDrive(attached: boolean): Drive {
  let position: string | boolean = attached
  return (event, current, type) => {
    const kind = typeof type === "string" ? type : undefined
    const [next, action] = transition(position, event, current, kind)
    position = next
    return action
  }
}

type ErrorSlot = { reason: unknown }
type Item = IteratorResult<StreamChunk>
type Reply = ErrorSlot | Item

export interface PullHost {
  next(): void
  now(): number
  current: PullTask | undefined
  delegated: boolean
  buffered: Reply | undefined
  late: Item | { error: ErrorSlot } | undefined
  unread: StreamChunk[]
  pending: Promise<unknown> | undefined
  interrupted: ErrorSlot | undefined
}

function release(host: PullHost) {
  const task = host.current!
  task.cancel()
  host.current = undefined
  return task
}

function finish(host: PullHost, eof: boolean, error?: ErrorSlot) {
  const task = release(host)
  const { chunks, wait } = task
  if (error) return task.resolve({ chunks, eof, error })
  task.resolve(!eof && wait ? { chunks, eof, wait } : { chunks, eof })
}

function close(host: PullHost, reason: ErrorSlot, action: number) {
  host.interrupted = reason
  if (action === grant.closeBuffered) host.late = host.buffered as Item
  if (action === grant.closeFailed) host.late = { error: host.buffered as ErrorSlot }
  host.buffered = undefined
  if (!host.current) return
  host.unread = host.current.chunks
  finish(host, true, reason)
}

function settle(host: PullHost, action: number, value: unknown) {
  if (action === grant.refuse) return release(host).reject((value as ErrorSlot).reason)
  if (action === grant.end) return finish(host, true, value === host.current ? undefined : value as ErrorSlot)
  if (action === grant.wake) host.current!.wait!.wakeAt = host.now()
  finish(host, false)
  if (action === grant.delegate) host.delegated = true
}

export function cursorReceipts(host: PullHost, send: Drive, timing?: Timing) {
  let direct = !timing

  function note(result: Item) {
    if (!timing) return host.current!.deliver(result)
    const chunk = result.value
    if (timing.firstOutputMs !== undefined) {
      send(receipt.timed, false)
      direct = true
    } else if (send(receipt.chunk, false, chunk?.type) === grant.stamp) {
      timing.firstOutputMs = host.now() - timing.started.monotonicMs
      direct = true
    }
  }

  function accept(reply: Reply, failed: boolean) {
    const task = host.current!
    if (task.wait) task.wait.lastReadAt = host.now()
    if (failed) return drive("end", reply)
    const item = reply as Item
    if (item.done) return drive("end", task)
    try { note(item) }
    catch (reason) { return drive("refused", { reason }) }
    if (task.append(item) === task.limit) return drive("filled", task)
    task.direct = direct
    host.next()
    task.check()
  }

  function start(task: PullTask, action: number) {
    if (action === grant.closed) return task.resolve({ chunks: [], eof: true, error: host.interrupted! })
    host.current = task
    if (task.waitMs !== undefined) {
      task.wait = { openedAt: host.now() }
      task.arm()
    }
    task.direct = direct
    if (action === grant.read) return host.next()
    if (action === grant.wait) return
    const reply = host.buffered!
    host.buffered = undefined
    accept(reply, action === grant.consumeFailure)
  }

  function arrival(reply: Reply, action: number, failed: boolean) {
    if (action === grant.lateFailure) { host.late = { error: reply as ErrorSlot }; return }
    if (action === grant.accept || action === grant.fail) return accept(reply, failed)
    if (!failed && !direct && !(reply as Item).done) note(reply as Item)
    if (action === grant.late) host.late = reply as Item
    else host.buffered = reply
  }

  function drive(op: keyof typeof receipt, value: unknown): void {
    const owns = op === "timeout" || op === "progress" ? host.current === value : host.current !== undefined
    const action = send(receipt[op], owns)
    host.delegated = false
    if (action === grant.ignore) return
    if (op === "pull") return start(value as PullTask, action)
    if (op === "close") return close(host, value as ErrorSlot, action)
    if (op === "value" || op === "error") return arrival(value as Reply, action, op === "error")
    settle(host, action, value)
  }
  return drive
}
