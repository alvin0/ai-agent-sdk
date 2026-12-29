import { systemRandomId } from "../../platform/adapter.ts"
import { detachedFrozen } from "../../primitives/index.ts"
import type {
  ApprovalBroker, ApprovalDecision, ApprovalRequest, ApprovalStateStore, InteractiveApprovalBroker,
  InteractiveApprovalBrokerOptions,
} from "../../agent/tool/approval.ts"
import type {
  InteractiveUserInputBroker, InteractiveUserInputBrokerOptions, UserInputBroker, UserInputDecision,
  UserInputRequest, UserInputResponse,
} from "../../agent/mode/user-input.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { responseProblem } from "./run-user-answers.ts"

type Broker = "approval" | "user-input"
type Limits = { max: number } | { error: string }
type Grant = { read: "signal" | "occupancy" } | { park: true } | { answer: "abort" } | { error: string }
type Waiter<T, D> = { request: T; finish(decision: D | "abort"): void }
const issued = new WeakSet<ApprovalRequest>()

export function issueApproval(input: Omit<ApprovalRequest, "approvalRequestId" | "providerCallId">) {
  const request = detachedFrozen({ ...input, approvalRequestId: systemRandomId(), providerCallId: input.callId })
  issued.add(request)
  return request
}

export function fixedApproval(decision: ApprovalDecision): ApprovalBroker {
  return { request: () => Promise.resolve(decision) }
}

export function fixedInput(response: UserInputResponse |
  ((request: UserInputRequest) => UserInputDecision | Promise<UserInputDecision>)): UserInputBroker {
  return { request: request => Promise.resolve(typeof response === "function" ? response(request) : response) }
}

function capacity(broker: Broker, value: number | undefined) {
  const max = value == null || Number.isFinite(value) ? value : 0
  const limits = toolPolicy<Limits>("broker", { op: "open", broker, max })
  if ("error" in limits) throw new RangeError(limits.error)
  return limits.max
}

function publish<T>(listeners: Set<(request: T) => void>, request: T) {
  for (const listener of [...listeners]) {
    try { listener(request) } catch { /* The application can still resolve or cancel the request. */ }
  }
}

function waitlist<T extends object, D>(broker: Broker, max: number, identify: (request: T) => string,
  consume?: (request: T) => boolean) {
  const waiters = new Map<string, Waiter<T, D>>()
  const listeners = new Set<(request: T) => void>()
  function park(request: T, signal?: AbortSignal) {
    const published = detachedFrozen(request)
    return new Promise<D | "abort">(resolve => {
      const id = identify(request)
      const finish = (decision: D | "abort") => {
        if (waiters.get(id) !== waiter) return
        waiters.delete(id)
        signal?.removeEventListener("abort", abort)
        resolve(decision)
      }
      function abort() { finish("abort") }
      const waiter = { request: published, finish }
      waiters.set(id, waiter)
      try { signal?.addEventListener("abort", abort, { once: true }) }
      catch (error) {
        if (waiters.get(id) === waiter) waiters.delete(id)
        throw error
      }
      publish(listeners, published)
    })
  }
  function request(value: T, signal?: AbortSignal): Promise<D | "abort"> {
    const fresh = consume?.(value) ?? true
    const facts = { op: "admit", broker, max, fresh }
    let grant = toolPolicy<Grant>("broker", facts)
    let aborted: boolean | undefined
    while ("read" in grant) {
      if (grant.read === "signal") {
        aborted = signal?.aborted === true
        grant = toolPolicy<Grant>("broker", { ...facts, aborted })
      } else {
        const id = identify(value)
        const duplicate = waiters.has(id) ? String(id) : undefined
        grant = toolPolicy<Grant>("broker", { ...facts, aborted, duplicate, count: waiters.size })
      }
    }
    if ("error" in grant) return Promise.reject(new Error(grant.error))
    if ("answer" in grant) return Promise.resolve(grant.answer)
    return park(value, signal)
  }
  function abortWhere(matches: (request: T) => boolean) {
    for (const waiter of [...waiters.values()]) if (matches(waiter.request)) waiter.finish("abort")
  }
  const methods = {
    request,
    pending: () => [...waiters.values()].map(waiter => waiter.request),
    onRequest(listener: (request: T) => void) {
      listeners.add(listener)
      return () => { listeners.delete(listener) }
    },
  }
  return { waiters, methods, abortWhere, abortAll() { abortWhere(() => true) } }
}

export function interactiveApproval(options: InteractiveApprovalBrokerOptions): InteractiveApprovalBroker {
  const { methods, waiters, abortWhere, abortAll } = waitlist<ApprovalRequest, ApprovalDecision>("approval",
    capacity("approval", options.maxPending), request => request.approvalRequestId,
    request => issued.delete(request))
  return {
    ...methods,
    resolve(id, decision) {
      if (!toolPolicy("broker", { op: "resolve", decision: typeof decision === "string" ? decision : "" })) return false
      const waiter = waiters.get(id)
      if (!waiter) return false
      waiter.finish(decision)
      return true
    },
    abortRun(id) { abortWhere(request => request.runId === id) },
    abortSession(id) { abortWhere(request => request.conversationId === id) },
    abortAll,
  }
}

export function interactiveInput(options: InteractiveUserInputBrokerOptions): InteractiveUserInputBroker {
  const { methods, waiters, abortAll } = waitlist<UserInputRequest, UserInputDecision>("user-input",
    capacity("user-input", options.maxPending), request => request.requestId)
  return {
    ...methods,
    resolve(id, response) {
      const waiter = waiters.get(id)
      if (!waiter || responseProblem(waiter.request.questions, response) !== undefined) return false
      waiter.finish(detachedFrozen(response))
      return true
    },
    abortAll,
  }
}

type RecordWork = "savePending" | "awaitDecision" | { saveDecision: null }
function record(receipt: "opened" | "saved" | { decided: null }) {
  return toolPolicy<RecordWork>("broker", { op: "persist", receipt })
}

export function persistentApproval(broker: ApprovalBroker, store: ApprovalStateStore): ApprovalBroker {
  const request = broker.request.bind(broker)
  const pendingRecord = store.savePending.bind(store)
  const decisionRecord = store.saveDecision.bind(store)
  return Object.freeze({
    async request(value: ApprovalRequest, signal?: AbortSignal): Promise<ApprovalDecision> {
      const owned = new AbortController()
      const combined = signal === undefined ? owned.signal : AbortSignal.any([signal, owned.signal])
      const pending = request(value, combined)
      void pending.catch(() => undefined)
      let work = record("opened")
      let decision: ApprovalDecision
      try {
        for (;;) {
          if (work === "savePending") {
            await pendingRecord(value, combined)
            work = record("saved")
          } else if (work === "awaitDecision") {
            decision = await pending
            work = record({ decided: null })
          } else {
            await decisionRecord(value, decision!, combined)
            return decision!
          }
        }
      } catch (error) {
        owned.abort(error)
        throw error
      }
    },
  })
}
