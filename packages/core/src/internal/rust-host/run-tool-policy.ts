import type { OpenRun, Action } from "./run-effect-ports.ts"
import type { Argument } from "./run-tool-handles.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { createApprovalRequest } from "../../agent/tool/approval.ts"
import { performLifecycleWave, type Accepted } from "./run-lifecycle-wave.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import type { ApprovalRequest, ApprovalDecision } from "../../agent/tool/approval.ts"
import { approvalEffect } from "./run-tool-approval.ts"
import type { ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { RunReadyMailbox } from "./run-ready-mailbox.ts"
import { resumeHost, trackHost } from "./host-executor.ts"
import type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"
import type { ToolFault } from "./run-protocol.ts"
import { toolContract, missing } from "./tool-host-contract.ts"
import { callable } from "./run-tool-after.ts"
import { toolWave } from "./run-pipeline-timer.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import type { Epoch, Verdict } from "./run-interceptors.ts"
import type { PreToolDecision } from "../../agent/tool/pipeline-contract.ts"

export type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"

export interface ToolCapabilities {
  lifecycle?: { registration: AdmissionCallbacks; runId?: string | undefined
    conversationId: string | undefined } | undefined
  approvalLedger?: RunCapabilities["approvalLedger"]
  approve?: ((call: ToolCallContext, reason?: string) => { request: ApprovalRequest;
    pending: Promise<ApprovalDecision> }) | undefined
  context(id: number): ToolCallContext
  replace(id: number, value: unknown): number
  fault(value: unknown): ToolFault
  getError(id: number): unknown
}


type Invoke = Extract<PolicyEffect, { kind: "invoke" }> & { call?: ToolCallContext }
type Next = (updated?: number) => Promise<PreToolDecision>
type Outcome = { failed: boolean; value: unknown }
type Waiter = {
  effect: Invoke; updated: number | undefined; resolve(value: PreToolDecision): void; reject(cause: unknown): void
  inner?: true; outcome?: Outcome
}

export function beforeState(policy: ToolInterceptor | undefined, cap: ToolCapabilities,
  { args, review, call }: { args: number; review: boolean; call?: ToolCallContext }) {
  const hook = policy?.before
  if (hook === undefined) missing("before")
  const context = call === undefined ? cap.context(args) : call
  let updated: number | undefined
  let finished = false
  let malformed = false
  const replaceArgs = (value: unknown) => {
    try {
      if (finished) context.tool?.parse?.(value)
      else updated = args = cap.replace(args, value)
    } catch { malformed = true }
  }
  const input = !review && policy!.rewritesArguments?.(context)
    ? Object.assign({}, context, { replaceArgs }) : context
  return {
    hook, input, context,
    enter(next: Next) {
      if (malformed) return Promise.resolve({ ...toolContract().invalidReplacement })
      const pending = next(updated)
      updated = undefined
      return pending
    },
    finish(verdict: Verdict) {
      finished = true
      return { verdict: malformed ? toolContract().callbacks.replacementVerdict : verdict, updated }
    },
  }
}

export function toolPolicyPort(policies: readonly ToolInterceptor[], cap: ToolCapabilities) {
  const active = new Set<Promise<unknown>>()
  const mailbox = new RunReadyMailbox<PolicyReceipt>()
  const watch = (task: Promise<unknown>) => trackHost(active, task)
  function failure(value: unknown) { return { ...cap.fault(value), kind: "failure" as const } }
  function failed(value: unknown) { mailbox.post(failure(value)) }
  const owner = policyOwner(policies, cap, { mailbox, watch, failed })
  const calls = new BeforeCalls(owner, failure)
  function close(_reason: unknown) {
    if (!calls.closed) {
      calls.closed = true
      mailbox.close()
      for (const [request, waiter] of Array.from(calls.waiting)) {
        if (waiter.outcome) calls.settle(request, waiter.outcome)
        else if (!waiter.inner) calls.detached(request, waiter)
      }
    }
    if (owner.answer) active.add(owner.answer)
    return active.size ? Promise.allSettled(active) : undefined
  }
  function perform(actions: readonly PolicyEffect[]): PolicyReceipt[] | Promise<PolicyReceipt[]> {
    const single = actions.find(action => action.kind === "hook" || action.kind === "parseHook")
    if (single) {
      if (actions.length !== 1) throw new TypeError(single.kind)
      return lifecycleEffect(owner, single)
    }
    for (const action of actions) {
      try {
        if (action.kind === "invoke") calls.start(action)
        else if (action.kind === "resolve") calls.resolve(action.epoch, action.request, action.verdict)
        else if (action.kind !== "hook" && action.kind !== "parseHook") approvalEffect(owner, action)
      } catch (error) { failed(error) }
    }
    return mailbox.take()
  }
  function packet({ id, actions }: { id: number; actions: PolicyEffect[] }) {
    return resumeHost(perform(actions), receipts => ({ kind: "toolPolicy" as const, id, receipts }))
  }
  return { close, perform, packet }
}

export function closePolicy(run: OpenRun) {
  run.policy?.port.close(new Error(toolContract().policyComplete))
  run.policy = undefined
  run.issueCapability = run.capabilities.perform
}

function openPolicy(run: OpenRun, slot: number) {
  if (run.policy) closePolicy(run)
  const { direct, leases, host, fault } = run
  const port = host.toolPolicyPort(direct?.policies ?? [], {
    lifecycle: lifecycleBinding(direct),
    approve: approvalBinding(direct), approvalLedger: direct?.approvalLedger, fault,
    context(id) { return leases.capability(id).context },
    getError(id) { return run.errors[id] },
    replace(id, input) {
      const { tool, context, slot } = leases.capability(id)
      const args = tool.tool.parse === undefined ? input : tool.tool.parse(input)
      return leases.store({ slot, tool: { ...tool, args }, context: { ...context, args } })
    },
  })
  run.issueCapability = run.perform
  run.policy = { slot, port }
  return port
}

function lifecycleBinding(direct: RunCapabilities | undefined) {
  if (direct?.lifecycle === undefined) return undefined
  const identity = direct.lifecycleIdentity ?? { conversationId: direct.conversationId, runId: direct.runId }
  return { registration: direct.lifecycle, ...identity }
}

function approvalBinding(direct: RunCapabilities | undefined) {
  if (direct?.approvals === undefined) return undefined
  const { approvals, runId, conversationId } = direct
  return ({ callId, toolName, args, turn, step, signal }: Argument["context"], reason?: string) => {
    const request = createApprovalRequest({ callId, toolName, args, turn, step,
      ...(runId !== undefined && { runId }), ...(conversationId !== undefined && { conversationId }),
      ...(reason !== undefined && { reason }) })
    return { request, pending: approvals.request(request, signal) }
  }
}

export function policy(run: OpenRun, effect: Action<"toolPolicy">) {
  const port = run.policy?.slot === effect.slot ? run.policy.port : openPolicy(run, effect.slot)
  if (!run.timers.has(effect.slot)) return port.packet(effect)
  const { id, actions } = effect
  return toolWave(run, effect, () => port.perform(actions),
    receipts => ({ kind: "toolPolicy", id, receipts }), error => run.failed(id, error), port.close)
}


type Channel = { mailbox: RunReadyMailbox<PolicyReceipt>
  watch(task: Promise<unknown>): void; failed(error: unknown): void }

function policyOwner(policies: readonly ToolInterceptor[], cap: ToolCapabilities, { mailbox, watch, failed }: Channel) {
  const owner = {
    policies, cap, mailbox, watch,
    track(task: Promise<unknown>) { watch(task.catch(failed)) },
    answer: undefined as Promise<PolicyReceipt> | undefined,
    replacing: undefined as Awaited<ReturnType<NonNullable<ToolInterceptor["permission"]>>> | undefined,
    asked: undefined as PreToolDecision | undefined,
    retained: [] as unknown[], hookArgs: undefined as number | undefined,
    fire(effect: Extract<PolicyEffect, { kind: "hook" }>, raw: boolean, permission: boolean) {
      const host = cap.lifecycle
      if (!host) missing("hook")
      const call = cap.context(effect.args)
      const { registration, runId, conversationId } = host
      const payload = { turn: call.turn, step: call.step, ...(runId !== undefined && { runId }),
        ...(conversationId !== undefined && { conversationId }),
        ...toolFields(effect, call, raw, permission ? this.asked : undefined) }
      // A permission wave may retain replacement arguments across its notification.
      if (!effect.notice) this.retained.length = 0
      this.hookArgs = effect.args
      const pending = performLifecycleWave(registration.callbacks, {
        wave: effect.wave, payload, foreground: call.signal, background: registration.signal,
        retain: value => this.retained.push(value) - 1, completeBackground: registration.completeBackground,
      })
      return resumeHost(pending, (reply: Accepted): PolicyReceipt[] => [{ kind: "hook", reply }])
    },
  }
  return owner
}

function lifecycleEffect(owner: ReturnType<typeof policyOwner>,
  action: Extract<PolicyEffect, { kind: "hook" | "parseHook" }>) {
  if (action.kind === "parseHook") return parseRetained(owner, action.handle)
  const { event } = action.wave
  const permission = event === "PermissionRequest"
  const reply = owner.fire(action, toolContract().payloadRaw.includes(event), permission)
  // The pending call is observable between the permission hook and the broker.
  return permission ? Promise.resolve(reply).then().then() : reply
}

function parseRetained(owner: ReturnType<typeof policyOwner>, handle: number): PolicyReceipt[] {
  const { retained, hookArgs } = owner
  try {
    if (!Object.hasOwn(retained, handle) || hookArgs === undefined) missing("replacement")
    let args: number | null
    try { args = owner.cap.replace(hookArgs, retained[handle]) }
    catch { args = null }
    return [{ kind: "hookParsed", args }]
  } finally {
    owner.hookArgs = undefined
    retained.length = 0
  }
}

function toolFields(effect: Extract<PolicyEffect, { kind: "hook" }>, call: ToolCallContext, raw: boolean,
  asked: PreToolDecision | undefined) {
  if (effect.notice) return { notificationType: effect.notice.notificationType, message: effect.notice.message }
  const { callId: toolCallId, toolName, args, parentCallId } = call
  const request = { toolCallId, toolName, args, ...(parentCallId !== undefined && { parentCallId }),
    ...(raw && { rawArguments: call.rawArguments }) }
  const reason = asked === undefined ? effect.reason ?? undefined : (asked as { reason?: string }).reason
  return { ...request, ...(reason !== undefined && { reason }), ...(effect.by != null && { by: effect.by }) }
}

class BeforeCalls {
  readonly waiting = new Map<number, Waiter>()
  readonly verdicts: PreToolDecision[] = []
  nextRequest = 0
  closed = false
  constructor(readonly owner: ReturnType<typeof policyOwner>,
    readonly failure: (error: unknown) => { kind: "failure" } & Omit<ToolFault, "kind">) {}

  capture(effect: Invoke, value: PreToolDecision): Verdict {
    if (!effect.decides) return { kind: "returned", handle: this.verdicts.push(value) - 1 }
    try { return { kind: "decision", value: this.terms(effect, value) } }
    catch (error) { return this.failure(error) }
  }
  terms({ asks, review, heard }: Invoke, value: PreToolDecision): Partial<PreToolDecision> {
    if (asks && value.kind === "allow") return {}
    if (value.kind === "deny") {
      const { reason, by } = value
      return { kind: "deny", reason, ...(by === undefined ? {} : { by }) }
    }
    if (!review && value.kind === "ask") {
      this.owner.asked = value
      if (!heard && this.owner.cap.lifecycle !== undefined) void value.reason
      return Object.assign({ kind: "ask" as const }, { kept: true })
    }
    return {}
  }
  settle(request: number, { failed, value }: Outcome) {
    const waiter = this.waiting.get(request)
    if (!waiter) return
    this.waiting.delete(request)
    if (failed) waiter.reject(value)
    else waiter.resolve(value as PreToolDecision)
  }
  detached(request: number, { effect, updated }: Waiter) {
    const before = this.owner.policies.map((item, index) => index > effect.policy && item.before != null)
    const next = toolPolicy<{ policy: number } | { value: PreToolDecision }>(
      "detachedBefore", { after: effect.policy, before })
    if ("value" in next) return this.settle(request, { failed: false, value: next.value })
    let call = effect.call!
    if (updated !== undefined) {
      try { call = this.owner.cap.context(updated) } catch { /* The original lease has expired. */ }
    }
    this.start({ ...effect, call, policy: next.policy, request, args: updated!, decides: false })
  }
  enter(effect: Invoke, updated?: number) {
    const request = this.nextRequest++
    return new Promise<PreToolDecision>((resolve, reject) => {
      const waiter = { effect, updated, resolve, reject }
      this.waiting.set(request, waiter)
      if (this.closed) return this.detached(request, waiter)
      const { epoch, invocation } = effect
      this.owner.mailbox.post({ kind: "enter", epoch, invocation, request,
        ...(updated === undefined ? {} : { updated }) })
    })
  }
  start(action: Invoke) {
    const policy = this.owner.policies[action.policy]
    const invocationPort = beforeState(policy, this.owner.cap, action)
    const effect = { ...action, call: invocationPort.context }
    const { request, invocation, epoch } = effect
    const waiter = request === undefined ? undefined : this.waiting.get(request)
    if (waiter) waiter.inner = true
    const finish = (threw: boolean, value: unknown) => {
      if (this.closed) {
        invocationPort.finish(undefined!)
        if (request !== undefined) this.settle(request, { failed: threw, value })
        return
      }
      if (waiter) waiter.outcome = { failed: threw, value }
      const verdict = threw ? this.failure(value) : this.capture(effect, value as PreToolDecision)
      const result = invocationPort.finish(verdict)
      const { updated } = result
      this.owner.mailbox.post({ kind: "return", epoch, invocation, verdict: result.verdict,
        ...(updated === undefined ? {} : { updated }) })
    }
    try {
      const next = () => invocationPort.enter(id => this.enter(effect, id))
      const pending = callable(invocationPort.hook) ?
        Reflect.apply(invocationPort.hook, policy, [invocationPort.input, next]) :
        invocationPort.hook.call(policy, invocationPort.input, next)
      this.owner.watch(Promise.resolve(pending)
        .then(value => finish(false, value), error => finish(true, error)))
    } catch (error) { finish(true, error) }
  }
  resolve(epoch: Epoch, request: number, verdict: Verdict) {
    const waiter = this.waiting.get(request)
    if (!waiter || waiter.effect.epoch !== epoch) missing("continuation")
    this.waiting.delete(request)
    switch (verdict.kind) {
      case "failure": return waiter.reject(this.owner.cap.getError(verdict.error))
      case "returned": return waiter.resolve(this.verdicts[verdict.handle]!)
      case "decision": return waiter.resolve(verdict.value as PreToolDecision)
      case "invalidArguments": return waiter.resolve({ ...toolContract().invalidReplacement })
    }
  }
}
