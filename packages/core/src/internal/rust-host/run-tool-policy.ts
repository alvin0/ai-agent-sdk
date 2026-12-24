import { performLifecycleWave, type Accepted } from "./run-lifecycle-wave.ts"
import type { AdmissionCallbacks } from "./run-lifecycle-admission.ts"
import type { ApprovalRequest, ApprovalDecision } from "../../agent/tool/approval.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import type { ToolCallContext, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import { RunReadyMailbox } from "./run-ready-mailbox.ts"

import { brokerReceipt } from "./tool-interceptor-decisions.ts"
import { resumeHost, trackHost } from "./host-executor.ts"
import { toolFlow } from "./tool-host-contract.ts"
import type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"
import type { ToolFault } from "./run-protocol.ts"
export type { PolicyEffect, PolicyReceipt } from "./run-interceptors.ts"

export interface ToolCapabilities {
  lifecycle?: { registration: AdmissionCallbacks; runId?: string; conversationId: string | undefined } | undefined
  approve?: ((call: ToolCallContext, reason?: string) => { request: ApprovalRequest;
    pending: Promise<ApprovalDecision> }) | undefined
  context(id: number): ToolCallContext
  replace(id: number, value: unknown): number
  fault(value: unknown): ToolFault
  getError(id: number): unknown
}

export function beforeState(callback: ToolInterceptor | undefined, cap: ToolCapabilities,
  { args, review }: { args: number; review: boolean }) {
  return { callback, cap, current: args, review, finished: false, malformed: false, updated: undefined, call: undefined,
    wrap: (replace: (value: unknown) => void) => ({ replaceArgs(value: unknown) { replace(value) } }).replaceArgs,
    plain: (hook: unknown, input: ToolCallContext) =>
      ({ hook, input, enter: (next: (id?: number) => unknown) => next(undefined),
      finish: (verdict: unknown) => ({ verdict }) }),
  }
}

export function toolPolicyPort(
  policies: readonly ToolInterceptor[],
  capabilities: ToolCapabilities,
  timed?: boolean,
) {
  async function permission(effect: Extract<PolicyEffect, { kind: "permission" }>) {
    const answer = await toolFlow("request", owner, effect)
    toolFlow("permission", owner, effect.args, answer)
  }

  async function deny(effect: Extract<PolicyEffect, { kind: "notifyDenial" }>) {
    const advance = toolFlow<() => { pending: unknown } | undefined>("deny", owner, effect)
    for (let step = advance(); step; step = advance()) await step.pending
  }

  const owner = toolFlow("policySetup", {
    policies, cap: capabilities, beforeState, permission, deny, brokerReceipt, ToolError, RunReadyMailbox, trackHost,
    wrap(invoke: () => unknown) { return { next: () => invoke() }.next },
    fire(...args: Parameters<typeof performLifecycleWave>) {
      return resumeHost(performLifecycleWave(...args), (reply: Accepted) => [{ kind: "hook", reply }])
    },
  }, timed)
  return {
    packet({ id, actions }: { id: number; actions: PolicyEffect[] }) {
      return resumeHost(this.perform(actions), receipts => ({ kind: "toolPolicy", id, receipts }))
    },
    perform(actions: readonly PolicyEffect[]): PolicyReceipt[] | Promise<PolicyReceipt[]> {
      return toolFlow("perform", owner, actions)
    },
    close(reason: unknown) {
      return toolFlow<Promise<unknown> | undefined>("policyClose", owner, reason)
    },
  }
}
