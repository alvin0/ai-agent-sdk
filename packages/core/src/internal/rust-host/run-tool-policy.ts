import { performLifecycleWave, type Accepted } from "./run-lifecycle-wave.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import type { ApprovalRequest, ApprovalDecision } from "../../agent/tool/approval.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import type { PreToolDecision, ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { RunReadyMailbox } from "./run-ready-mailbox.ts"

import {
  bound, invalidReplacement, permissionReceipt, approvalPort, brokerReceipt, parseReplacement, policyWaiter,
} from "./tool-interceptor-decisions.ts"
import { hookPayload, beforeInvocation } from "./tool-hook-callback.ts"
import type { Epoch, Verdict, PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"
export type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"

type ToolWave = Extract<PolicyEffect, { kind: "hook" }>
type Waiter = { resolve(decision: PreToolDecision): void; reject(reason: unknown): void }

export interface ToolCapabilities {
  lifecycle?: { registration: AdmissionCallbacks; runId?: string; conversationId: string | undefined } | undefined
  approve?: ((call: ToolCallContext, reason?: string) => { request: ApprovalRequest; pending: Promise<ApprovalDecision> }) | undefined
  context(id: number): ToolCallContext
  replace(id: number, value: unknown): number
  error(value: unknown): number
  getError(id: number): unknown
}

export function toolPolicyPort(
  policies: readonly ToolInterceptor[],
  capabilities: ToolCapabilities,
  timed?: boolean,
) {
  const mailbox = new RunReadyMailbox<PolicyReceipt>()
  const active = timed ? new Set<Promise<unknown>>() : undefined
  const watch = (pending: Promise<unknown>) => {
    if (active === undefined) return
    active.add(pending)
    void pending.then(() => active.delete(pending), () => active.delete(pending))
  }
  const waiters = new Map<number, { epoch: Epoch; waiter: Waiter }>()
  let nextRequest = 0
  let brokerAnswer: Promise<PolicyReceipt> | undefined

  const retained: unknown[] = []
  let hookArgs: number | undefined

  function fire(effect: ToolWave): PolicyReceipt[] | Promise<PolicyReceipt[]> {
    const host = bound(capabilities.lifecycle, "hook")
    const context = capabilities.context(effect.args)
    retained.length = 0
    hookArgs = effect.args
    const output = performLifecycleWave(host.registration.callbacks, {
      wave: effect.wave,
      payload: hookPayload(host, context, effect),
      foreground: context.signal, background: host.registration.signal,
      retain: value => retained.push(value) - 1,
      completeBackground: host.registration.completeBackground,
    })
    const complete = (reply: Accepted): PolicyReceipt[] => [{ kind: "hook", reply }]
    return output instanceof Promise ? output.then(complete) : complete(output)
  }

  function parse(handle: number): PolicyReceipt[] {
    try {
      return [parseReplacement(capabilities, hookArgs, retained, handle)]
    } finally {
      hookArgs = undefined
      retained.length = 0
    }
  }

  function handle(effect: PolicyEffect): void {
    switch (effect.kind) {
      case "invoke": return invoke(effect)
      case "resolve": return resolve(effect)
      case "permission":
        watch(permission(effect).catch(failed))
        return
      case "broker":
        return startBroker(effect)
      case "invalidApproval":
        return failed(ToolError.fatal(effect.message, effect.code))
      case "awaitBroker":
        return awaitBroker()
      case "notifyDenial":
        watch(deny(effect).catch(failed))
    }
  }

  function startBroker(effect: Extract<PolicyEffect, { kind: "broker" }>): void {
    const approve = approvalPort(capabilities, brokerAnswer)
    const { request, pending } = approve.call(capabilities, capabilities.context(effect.args), effect.reason ?? undefined)
    brokerAnswer = Promise.resolve(pending).then(brokerReceipt).catch(error => ({ kind: "failure", error: capabilities.error(error) }))
    watch(brokerAnswer)
    mailbox.post({ kind: "brokerStarted", request })
  }

  function awaitBroker(): void {
    const pending = bound(brokerAnswer, "pending")
    brokerAnswer = undefined
    void pending.then(receipt => mailbox.post(receipt))
  }

  function failed(error: unknown) {
    mailbox.post({ kind: "failure", error: capabilities.error(error) })
  }

  function invoke(effect: Extract<PolicyEffect, { kind: "invoke" }>) {
    const { epoch, invocation, policy } = effect
    const callback = policies[policy]
    const invocationPort = beforeInvocation(callback, capabilities, effect)
    const address = { epoch, invocation }
    const enter = (updated?: number) => {
      const request = nextRequest++
      return new Promise<PreToolDecision>((resolve, reject) => {
        waiters.set(request, { epoch, waiter: { resolve, reject } })
        mailbox.post({ kind: "enter", ...address, request, ...(updated === undefined ? {} : { updated }) })
      })
    }
    const next = () => invocationPort.enter(enter)
    const finish = (verdict: Verdict) => mailbox.post({
      kind: "return", ...address, ...invocationPort.finish(verdict),
    })
    try {
      watch(Promise.resolve(invocationPort.hook.call(callback, invocationPort.input, next)).then(
        value => finish({ kind: "decision", value }),
        error => finish({ kind: "failure", error: capabilities.error(error) }),
      ))
    } catch (error) {
      finish({ kind: "failure", error: capabilities.error(error) })
    }
  }

  function resolve(effect: Extract<PolicyEffect, { kind: "resolve" }>) {
    const open = policyWaiter(waiters.get(effect.request), effect.epoch)
    waiters.delete(effect.request)
    switch (effect.verdict.kind) {
      case "decision":
        open.waiter.resolve(effect.verdict.value)
        return
      case "invalidArguments":
        open.waiter.resolve(invalidReplacement())
        return
      case "failure":
        open.waiter.reject(capabilities.getError(effect.verdict.error))
    }
  }

  async function permission(effect: Extract<PolicyEffect, { kind: "permission" }>) {
    const policy = policies[effect.policy]
    const handler = bound(policy?.permission, "permission")
    const call = capabilities.context(effect.args)
    const answer = await handler.call(policy, call, effect.reason ?? undefined)
    mailbox.post(permissionReceipt(answer, capabilities, effect.args))
  }

  async function deny(effect: Extract<PolicyEffect, { kind: "notifyDenial" }>) {
    const call = capabilities.context(effect.args)
    for (const index of effect.policies) {
      const policy = policies[index]
      await bound(policy?.denied, "denied").call(policy, call, effect.reason, effect.by)
    }
    mailbox.post({ kind: "denied" })
  }

  return {
    perform(actions: readonly PolicyEffect[]): PolicyReceipt[] | Promise<PolicyReceipt[]> {
      const first = actions[0]
      if (actions.length === 1 && first?.kind === "hook") return fire(first)
      if (actions.length === 1 && first?.kind === "parseHook") return parse(first.handle)
      for (const action of actions) {
        if (action.kind === "hook" || action.kind === "parseHook") throw new TypeError(action.kind)
      }
      for (const action of actions) {
        try { handle(action) } catch (error) { failed(error) }
      }
      return mailbox.take()
    },
    close(reason: unknown) {
      mailbox.close()
      for (const { waiter } of waiters.values()) waiter.reject(reason)
      waiters.clear()
      if (active?.size) return Promise.allSettled(active)
      return undefined
    },
  }
}
