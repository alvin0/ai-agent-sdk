import { performLifecycleWave, type Accepted } from "./run-lifecycle-wave.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import type { ApprovalRequest, ApprovalDecision } from "../../agent/tool/approval.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import type { PreToolDecision, ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { RunReadyMailbox } from "./run-ready-mailbox.ts"

import { brokerReceipt } from "./tool-interceptor-decisions.ts"
import { resumeHost, trackHost } from "./host-executor.ts"
import { toolFlow } from "./tool-host-contract.ts"
import type { Verdict, PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"
export type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"

export interface ToolCapabilities {
  lifecycle?: { registration: AdmissionCallbacks; runId?: string; conversationId: string | undefined } | undefined
  approve?: ((call: ToolCallContext, reason?: string) => { request: ApprovalRequest; pending: Promise<ApprovalDecision> }) | undefined
  context(id: number): ToolCallContext
  replace(id: number, value: unknown): number
  error(value: unknown): number
  getError(id: number): unknown
}

type Before = {
  input: ToolCallContext
  hook: NonNullable<ToolInterceptor["before"]>
  enter(next: (id?: number) => Promise<PreToolDecision>): Promise<PreToolDecision>
  finish(verdict: Verdict): { verdict: Verdict; updated?: number }
}

const wrap = (replace: (value: unknown) => void) => ({ replaceArgs(value: unknown) { replace(value) } }).replaceArgs

export function beforeInvocation(callback: ToolInterceptor | undefined, cap: ToolCapabilities,
  { args, review }: { args: number; review: boolean }): Before {
  return toolFlow("before", { callback, cap, current: args, review, wrap, plain, finished: false, malformed: false, updated: undefined, call: undefined })
}

function plain(hook: Before["hook"], input: ToolCallContext): Before {
  return { hook, input, enter: next => next(undefined), finish: verdict => ({ verdict }) }
}

export function toolPolicyPort(
  policies: readonly ToolInterceptor[],
  capabilities: ToolCapabilities,
  timed?: boolean,
) {
  const mailbox = new RunReadyMailbox<PolicyReceipt>()
  const active = timed ? new Set<Promise<unknown>>() : undefined
  const watch = (task: Promise<unknown>) => trackHost(active, task)
  const waiting = new Map<number, { scope: number; resolve(value: PreToolDecision): void; reject(error: unknown): void }>()

  function failed(error: unknown) {
    mailbox.post({ kind: "failure", error: capabilities.error(error) })
  }

  let nextRequest = 0
  function invoke(
    { epoch, invocation }: Extract<PolicyEffect, { kind: "invoke" }>,
    callback: ToolInterceptor, invocationPort: Before,
  ) {
    function enter(updated?: number) {
      const request = nextRequest++
      return new Promise<PreToolDecision>((resolve, reject) => {
        waiting.set(request, { scope: epoch, resolve, reject })
        const receipt: PolicyReceipt = { kind: "enter", epoch, invocation, request }
        if (updated !== undefined) receipt.updated = updated
        mailbox.post(receipt)
      })
    }
    const next = () => invocationPort.enter(enter)
    function finish(verdict: Verdict) {
      mailbox.post({ kind: "return", epoch, invocation, ...invocationPort.finish(verdict) })
    }
    function reject(error: unknown) { finish({ kind: "failure", error: capabilities.error(error) }) }
    try {
      const pending = Promise.resolve(invocationPort.hook.call(callback, invocationPort.input, next))
      watch(pending.then(value => finish({ kind: "decision", value }), reject))
    } catch (error) { reject(error) }
  }

  async function permission(effect: Extract<PolicyEffect, { kind: "permission" }>) {
    const answer = await toolFlow("request", owner, effect)
    toolFlow("permission", owner, effect.args, answer)
  }

  async function deny(effect: Extract<PolicyEffect, { kind: "notifyDenial" }>) {
    const advance = toolFlow<() => { pending: unknown } | undefined>("deny", owner, effect)
    for (let step = advance(); step; step = advance()) await step.pending
  }

  const owner = {
    policies, cap: capabilities, mailbox, waiting, invoke, before: beforeInvocation, permission, deny, watch, failed, retained: [],
    answer: undefined, hookArgs: undefined, brokerReceipt,
    track(task: Promise<void>) { watch(task.catch(failed)) },
    fatal(message: string, code: string) { failed(ToolError.fatal(message, code)) },
    fire(...args: Parameters<typeof performLifecycleWave>) {
      return resumeHost(performLifecycleWave(...args), (reply: Accepted) => [{ kind: "hook", reply }])
    },
  }
  return {
    packet({ id, actions }: { id: number; actions: PolicyEffect[] }) {
      return resumeHost(this.perform(actions), receipts => ({ kind: "toolPolicy", id, receipts }))
    },
    perform(actions: readonly PolicyEffect[]): PolicyReceipt[] | Promise<PolicyReceipt[]> {
      return toolFlow("perform", owner, actions)
    },
    close(reason: unknown) {
      mailbox.close()
      for (const waiter of waiting.values()) waiter.reject(reason)
      waiting.clear()
      if (active?.size) return Promise.allSettled(active)
      return undefined
    },
  }
}
