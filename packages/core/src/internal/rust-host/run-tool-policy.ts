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

  function open(request: number, scope: number, receipt: PolicyReceipt) {
    return new Promise<PreToolDecision>((resolve, reject) => {
      waiting.set(request, { scope, resolve, reject })
      mailbox.post(receipt)
    })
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
    wrap(invoke: () => unknown) { return { next: () => invoke() }.next },
    policies, cap: capabilities, mailbox, waiting, open, before: beforeInvocation, nextRequest: 0, permission, deny, watch, failed, retained: [],
    answer: undefined, hookArgs: undefined, brokerReceipt,
    track(task: Promise<void>) { watch(task.catch(failed)) },
    fatal(message: string, code: string) { failed(ToolError.fatal(message, code)) },
    fire(...args: Parameters<typeof performLifecycleWave>) {
      return resumeHost(performLifecycleWave(...args), (reply: Accepted) => [{ kind: "hook", reply }])
    },
  }
  return {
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
