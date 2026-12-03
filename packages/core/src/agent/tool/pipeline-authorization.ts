import { createApprovalRequest, type ApprovalBroker, type ApprovalRequest } from './approval.ts'
import { TOOL_ERROR_CODES, ToolError } from './errors.ts'
import { approvalPolicyCodes, classifyApproval, matchesPreToolDecision } from './permission.ts'
import type { AuthorizationOutcome, PreparedToolCall, PreToolDecision, ToolInterceptor } from './pipeline.ts'
import { chain, toolFailure } from './pipeline-support.ts'

type Final = Extract<AuthorizationOutcome, { kind: 'final' }>

export class ToolAuthorization {
  context: PreparedToolCall['context']
  private readonly policies: readonly ToolInterceptor[]
  private invalid: string | undefined

  constructor(private readonly prepared: PreparedToolCall) {
    this.context = prepared.context
    this.policies = prepared.options.interceptors ?? []
  }

  private replaceArgs(args: unknown): void {
    try {
      const tool = this.context.tool
      this.context = { ...this.context, args: tool?.parse === undefined ? args : tool.parse(args) }
    } catch {
      // A parser can echo hook-supplied values that the model has never seen.
      this.invalid = 'a policy supplied invalid replacement arguments'
    }
  }

  private invalidArguments(): Final {
    return { kind: 'final',
      result: toolFailure('invalid arguments: ' + this.invalid, TOOL_ERROR_CODES.INVALID_ARGUMENTS),
    }
  }

  private async deny(
    reason: string | undefined, by: 'hook' | 'interceptor' | 'approver' = 'interceptor',
  ): Promise<Final> {
    reason ??= by === 'hook' ? 'permission denied by hook' : 'permission denied'
    for (const policy of this.policies) if (policy.denied !== undefined) await policy.denied(this.context, reason, by)
    return { kind: 'final', result: toolFailure(reason, TOOL_ERROR_CODES.DENIED) }
  }

  private decide(review = false): Promise<PreToolDecision> {
    return chain<PreToolDecision>(
      this.policies,
      policy => policy.before === undefined ? undefined : next => policy.before!(
        !review && policy.rewritesArguments?.(this.context)
          ? { ...this.context, replaceArgs: args => this.replaceArgs(args) } : this.context,
        () => this.invalid === undefined ? next() : Promise.resolve({ kind: 'deny', reason: this.invalid }),
      ),
      () => Promise.resolve({ kind: 'allow' }),
    )()
  }

  async evaluate(): Promise<Final | undefined> {
    const decision = await this.decide()
    if (this.invalid !== undefined) return this.invalidArguments()
    if (matchesPreToolDecision(decision, 'deny')) return this.deny(decision.reason, decision.by ?? 'interceptor')
    if (matchesPreToolDecision(decision, 'ask')) return this.approve(decision)
    return undefined
  }

  private async approve(decision: Extract<PreToolDecision, { kind: 'ask' }>): Promise<Final | undefined> {
    let allowed = false
    for (const policy of this.policies) {
      if (policy.permission === undefined) continue
      const answer = await policy.permission(this.context, decision.reason)
      if (answer.decision === 'deny') return this.deny(answer.reason, answer.by)
      if (answer.decision === 'abort') throw ToolError.fatal(
        answer.reason ?? 'permission aborted by hook', TOOL_ERROR_CODES.ABORTED)
      if (answer.updatedArgs !== undefined) {
        const failure = await this.reviewReplacement(answer.updatedArgs)
        if (failure !== undefined) return failure
        allowed = false
      }
      if (answer.decision === 'allow') allowed = true
    }
    if (allowed) return undefined
    return this.approveWithBroker(decision)
  }

  private async approveWithBroker(decision: Extract<PreToolDecision, { kind: 'ask' }>): Promise<Final | undefined> {
    const final = await approveToolCall({ ...this.prepared, context: this.context }, decision)
    if (final?.result.isError && this.policies.some(policy => policy.denied !== undefined)) {
      return this.deny(final.result.error.message, 'approver')
    }
    return final
  }

  private async reviewReplacement(args: unknown): Promise<Final | undefined> {
    this.replaceArgs(args)
    if (this.invalid !== undefined) return this.invalidArguments()
    const reviewed = await this.decide(true)
    if (matchesPreToolDecision(reviewed, 'deny')) return this.deny(reviewed.reason, reviewed.by ?? 'interceptor')
    return undefined
  }
}

export async function approveToolCall(
  prepared: PreparedToolCall, decision: Extract<PreToolDecision, { kind: 'ask' }>,
): Promise<Extract<AuthorizationOutcome, { kind: 'final' }> | undefined> {
  const broker = prepared.options.approvals
  if (broker === undefined) {
    return { kind: 'final', result: toolFailure(
      decision.reason ?? 'this tool requires approval, and no approver is configured',
      TOOL_ERROR_CODES.DENIED,
    ) }
  }
  const request = createApprovalRequest({
    ...prepared.options.position,
    callId: prepared.context.callId, toolName: prepared.context.toolName,
    args: prepared.context.args, turn: prepared.context.turn, step: prepared.context.step,
    ...decision.reason === undefined ? {} : { reason: decision.reason },
  })
  const answer = classifyApproval(await awaitApproval(prepared, broker, request))
  if (answer === approvalPolicyCodes.allow) return undefined
  if (answer === approvalPolicyCodes.abort) throw ToolError.fatal('the turn was withdrawn while awaiting approval',
    TOOL_ERROR_CODES.ABORTED)
  if (answer === approvalPolicyCodes.deny) return { kind: 'final', result: toolFailure(
    decision.reason ?? `the call to "${prepared.context.toolName}" was not approved`,
    TOOL_ERROR_CODES.DENIED,
  ) }
  throw ToolError.fatal('invalid approval decision', 'INVALID_APPROVAL_DECISION')
}
async function awaitApproval(prepared: PreparedToolCall, broker: ApprovalBroker, request: ApprovalRequest) {
  // Start the broker first. The streamed approval event is backpressured, and
  // a UI is allowed to answer synchronously while handling it. Publishing
  // before request() installs its waiter loses that answer and parks forever.
  const publication = new AbortController()
  const signal = AbortSignal.any([prepared.context.signal, publication.signal])
  const pending = broker.request(request, signal)
  // The broker can fail while the request event waits for its consumer.
  void pending.catch(() => undefined)
  try {
    await prepared.options.onApprovalRequest?.(request)
  } catch (error: unknown) {
    publication.abort(error)
    await pending.catch(() => undefined)
    prepared.options.onApprovalSettled?.('error', error)
    throw error
  }
  let answer: Awaited<ReturnType<ApprovalBroker['request']>>
  try {
    answer = await pending
    prepared.options.onApprovalSettled?.(
      answer === 'abort' || prepared.context.signal.aborted ? 'aborted' : 'success',
    )
  } catch (error) {
    prepared.options.onApprovalSettled?.(prepared.context.signal.aborted ? 'aborted' : 'error', error)
    throw error
  }
  return answer
}
