import type { Wave, Receipt, Accepted } from "./run-receipts.ts"
export type { Wave, Receipt, Accepted } from "./run-receipts.ts"
import type { LifecycleHooksConfig } from "./agent-hook-registry.ts"
import type { HookBaseInput, HookEventName, HookRegistration } from "../../agent/hooks/types.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { toolContract, missing } from "./tool-host-contract.ts"
import { timedScope } from "./run-abort-scope.ts"
import { runStamp } from "./run-model-io.ts"

export type Payload = Omit<HookBaseInput, "hookEventName" | "signal"> & Record<string, unknown>

type Parameters = {
  wave: Wave & { member?: { agentId: string; agentType: string } }
  payload: Payload
  foreground: AbortSignal
  background: AbortSignal | undefined
  awaitForegroundTeardown?: boolean | undefined
  retain(value: unknown): number
  completeBackground(receipt: Receipt): void
}

type CapturedRegistration = HookRegistration<HookEventName>

type HookCapture = readonly [
  HookEventName, CapturedRegistration["onFailure"], unknown, unknown, number | undefined, string | null,
]

type Registration = { callbacks: CapturedRegistration[]; metadata: HookCapture[] }

function scalar(value: unknown) {
  return value === undefined || typeof value === "string" || typeof value === "boolean" ? value : {}
}

function eventEntries(source: object, keys: readonly HookEventName[]) {
  const proto = Object.getPrototypeOf(source)
  if (proto === null || proto === Object.prototype) return Object.entries(source)
  const fields: Record<string, unknown> = {}
  for (const event of keys) {
    const value = Reflect.get(source, event)
    if (value !== undefined) fields[event] = value
  }
  return Object.entries(fields)
}

function captureRow(state: Registration, event: HookEventName, row: CapturedRegistration) {
  const { onFailure, async: detached, matcher, timeoutMs, id } = row
  state.callbacks.push(row)
  state.metadata.push([event, onFailure, scalar(detached), scalar(matcher), timeoutMs,
    typeof id === "string" ? id : null])
}

export function registerHooks(sources: readonly object[]) {
  const state: Registration = { callbacks: [], metadata: [] }
  const keys = toolContract().hookEvents
  for (const source of sources) {
    for (const [event, listed] of eventEntries(source, keys)) {
      if (!keys.includes(event as HookEventName) || listed == null) continue
      for (const row of Array.isArray(listed) ? listed : [listed]) {
        captureRow(state, event as HookEventName, row)
      }
    }
  }
  return state
}

type Transfer = { entries: HookCapture[]; answers: Receipt[] }

// Receipts use indexes in their sender's registration list. Retain the list of facts without retaining callbacks.
class ScopeMailbox {
  readonly controller = new AbortController()
  readonly batches = new Map<object, Transfer>()
  session = false

  collect(current: object) {
    let result: Transfer[] | undefined
    for (const [sender, batch] of this.batches) {
      if (current === sender) continue
      this.batches.delete(sender)
      ;(result ??= []).push(batch)
    }
    return result
  }

  discard() {
    this.controller.abort()
    this.batches.clear()
  }
}

const inboxes = new WeakMap<object, ScopeMailbox>()

export function lifecycleMailbox(registry: object | undefined, session = false) {
  if (!registry) return
  let inbox = inboxes.get(registry)
  if (!inbox) {
    inbox = new ScopeMailbox()
    inboxes.set(registry, inbox)
  }
  if (session) inbox.session = true
  return inbox
}

// Session cleanup may still be using the callbacks until SessionEnd settles. A direct-only scope has no cleanup.
export function retireMailbox(registry: object | undefined, ending: Promise<void>) {
  if (!registry) return
  const inbox = inboxes.get(registry)
  if (!inbox) return
  inboxes.delete(registry)
  if (!inbox.session) return inbox.discard()
  const discard = () => inbox.discard()
  void ending.then(discard, discard)
}

export function captureLifecycle(config: LifecycleHooksConfig, owner?: ScopeMailbox) {
  return lifecycleInstance(registerHooks(Array.isArray(config) ? Array.from(config) : [config]), owner)
}

export function lifecycleInstance({ callbacks, metadata }: Registration, owner?: ScopeMailbox) {
  const sender = {}
  const batches = owner?.batches ?? new Map<object, Transfer>()
  let controller: AbortController | undefined
  let closed = false
  const state = {
    callbacks, metadata,
    skills: undefined as import("./run-skill-events.ts").SkillBinding | undefined,
    get signal(): AbortSignal | undefined {
      if (owner) return owner.controller.signal
      if (!closed) controller ??= new AbortController()
      return controller?.signal
    },
    completeBackground(receipt: Receipt) {
      if (owner?.controller.signal.aborted || (closed && !owner)) return
      let batch = batches.get(sender)
      if (!batch) {
        batch = { entries: state.metadata, answers: [] }
        batches.set(sender, batch)
      }
      batch.answers.push(receipt)
    },
    transferred() {
      return owner?.collect(sender)
    },
    drain() {
      const batch = batches.get(sender)
      batches.delete(sender)
      return batch?.answers
    },
    close() {
      closed = true
      controller?.abort()
      if (!owner) batches.clear()
    },
  }
  return state
}

type Ticket = { index: number; parent: "foreground" | "background"; race: "signal" | "timeout"
  channel: "foreground" | "background" }
type Launch = Pick<Accepted, "background" | "unmatched"> & { selected: Ticket[]; error?: string }
type Retain = Parameters["retain"]

export function matchExpression(callbacks: readonly CapturedRegistration[], id: number, name: string) {
  const matcher = callbacks[id]!.matcher as RegExp
  return new RegExp(matcher.source, matcher.flags).test(name)
}

function plan(callbacks: readonly CapturedRegistration[], parameters: Parameters) {
  const { handlers, subject } = parameters.wave
  const matches = handlers.filter(row => row.matchRegex).map(({ id }) => matchExpression(callbacks, id, subject!))
  const result = toolPolicy<Launch>("hookLaunch", { handlers, matches,
    foregroundAborted: parameters.foreground.aborted, hasBackground: parameters.background !== undefined,
    awaitForegroundTeardown: Boolean(parameters.awaitForegroundTeardown) })
  if (result.error) throw new TypeError(result.error)
  return result
}

export function performLifecycleWave(
  callbacks: readonly CapturedRegistration[], parameters: Parameters,
): Accepted | Promise<Accepted> {
  const { selected, unmatched, background } = plan(callbacks, parameters)
  const inputs: Payload[] = []
  try {
    for (const _ of selected) inputs.push(structuredClone(inputs[0] ?? parameters.payload))
  } catch { return { unmatched, background: [], receipts: [], copyFailed: true } }
  const foreground: (Receipt | Promise<Receipt>)[] = []
  selected.forEach((ticket, index) => {
    const row = parameters.wave.handlers[ticket.index]!
    const value = invoke(parameters, ticket, callbacks[row.id]!, inputs[index]!)
    if (ticket.channel === "foreground") foreground.push(value)
    else if (value instanceof Promise) void value.then(parameters.completeBackground)
    else parameters.completeBackground(value)
  })
  const finish = (receipts: Receipt[]) => ({ unmatched, background, receipts })
  return foreground.some(value => value instanceof Promise) ? Promise.all(foreground).then(finish) :
    finish(foreground as Receipt[])
}

function invoke(parameters: Parameters, ticket: Ticket, registration: CapturedRegistration, input: Payload) {
  const row = parameters.wave.handlers[ticket.index]!
  const parent = parameters[ticket.parent]!
  const scope = timedScope(parent, row.timeoutMs)
  const { signal, timeout, close } = scope
  const started = runStamp()
  const expired = {}
  function finish(value: unknown, threw = false): Receipt {
    const output = threw || signal.aborted ? undefined : project(value, row.fields, parameters.retain)
    const window = [started, runStamp()]
    const result = { kind: "observed" as const, returned: !threw && value !== expired, threw,
      timedOut: timeout.aborted, aborted: parent.aborted, label: undefined, output, window }
    return { id: row.id, result }
  }
  function failed() { return finish(undefined, true) }
  try {
    parameters.foreground.throwIfAborted()
    signal.throwIfAborted()
    if (parameters.wave.member) Object.assign(input, parameters.wave.member)
    input.hookEventName = parameters.wave.event
    input.signal = signal
    const value = invokeHandler(registration, input, signal)
    if (typeof (value as PromiseLike<unknown> | undefined)?.then === "function") {
      const cancellation = scope.cancellation(() => expired, scope[ticket.race])
      return Promise.race([value, cancellation]).then(answer => finish(answer)).catch(failed).finally(close)
    }
    const receipt = finish(value)
    close()
    return receipt
  } catch {
    close()
    return failed()
  }
}

// 0.1.19 starts a member's handlers through the session's promise chain.
// Even the synchronous result races cancellation and joins the foreground wave.
function invokeHandler(registration: CapturedRegistration, input: Payload, signal: AbortSignal) {
  const call = () => registration.handler(input as never)
  if (input.agentId === undefined) return call()
  if (input.hookEventName !== "SessionStart" && input.hookEventName !== "SubagentStart") return call()
  return Promise.resolve().then(() => {
    signal.throwIfAborted()
    return call()
  })
}

function project(output: unknown, fields: readonly string[], retain: Retain) {
  const result: Record<string, unknown> = {}
  if (output === undefined) return result
  if (typeof output !== "object" || output === null || Array.isArray(output)) {
    throw new TypeError(toolContract().invalidHookOutput)
  }
  for (const name of fields) {
    if (!Object.hasOwn(output, name)) continue
    const value: unknown = Reflect.get(output, name)
    if (value !== undefined) result[name] = field(name, value, retain)
  }
  return result
}

function field(name: string, value: unknown, retain: Retain) {
  if (name !== "updatedArgs" && name !== "updatedResult") {
    return typeof value === "string" || typeof value === "boolean" ? value : null
  }
  const blocks = name === "updatedResult"
  const data = blocks ? structuredClone(value) : value
  JSON.stringify(data)
  return { handle: retain(data), shape: shape(data, retain, new Set()), ...(blocks && { blocks: data }) }
}

function shape(value: unknown, retain: Retain, ancestors: Set<object>): object {
  if (value === null) return { kind: "null" }
  const kind = typeof value
  switch (kind) {
    case "undefined": return { kind }
    case "boolean":
    case "string": return { kind, value }
    case "number": return { kind, value: Object.is(value, -0) ? "-0" : String(value) }
    case "object": return objectShape(value as object, retain, ancestors)
    default: return { kind: "opaque", handle: retain(value) }
  }
}

function objectShape(value: object, retain: Retain, ancestors: Set<object>) {
  const proto: unknown = Object.getPrototypeOf(value)
  if (proto === Date.prototype) return { kind: "date", value: String(Date.prototype.getTime.call(value)) }
  const array = Array.isArray(value)
  if (!array && proto !== null && proto !== Object.prototype) return { kind: "opaque", handle: retain(value) }
  if (ancestors.has(value)) throw new TypeError(toolContract().invalidHookOutput)
  ancestors.add(value)
  const pairs = Object.keys(value).map(key => [key, shape(Reflect.get(value, key), retain, ancestors)])
  const entries = Object.fromEntries(pairs)
  ancestors.delete(value)
  return array ? { kind: "array", length: value.length, entries } :
    { kind: "object", nullPrototype: proto === null, entries }
}

type ToolPayload = { fields: { result: import("../../agent/tool/definition.ts").ToolExecutionResult }
  toolClock: { start?: number; end?: number } }

export function resultFields(source: Payload) {
  if (source.toolClock === undefined) return { ...source }
  const { fields, toolClock: { start, end } } = source as ToolPayload
  const { result } = fields
  return { ...fields, ...(result.isError && { error: result.error }),
    ...(typeof start === "number" && typeof end === "number" && { durationMs: end - start }) }
}

export function resultPort(run: { marks: { reached: boolean }
  direct: import("./run-capabilities.ts").RunCapabilities | undefined }) {
  return (wave: Wave, source: Payload, foreground: AbortSignal) => {
    run.marks.reached = true
    const direct = run.direct
    const life = direct?.lifecycle
    if (!life) missing("resultWave")
    const identity = direct.lifecycleIdentity ?? { conversationId: direct.conversationId, runId: direct.runId }
    const payload = { ...resultFields(source), ...(identity.conversationId !== undefined && identity) }
    let handle = 0
    return performLifecycleWave(life.callbacks, { wave, payload: payload as Payload, foreground,
      background: life.signal ?? foreground,
      retain: () => handle++, completeBackground: life.completeBackground })
  }
}
