import type { UsageEstimationInput, UsageEstimator, UsagePolicy } from '../../agent/accounting/report.ts'
import type { TurnHooks } from '../../agent/loop/events.ts'
import type { LifecycleHooksConfig } from '../../agent/hooks/registry.ts'
import { HOOK_EVENT_NAMES, type HooksConfig, type HookRegistration } from '../../agent/hooks/types.ts'
import type { UserInputBroker, UserInputDecision, UserInputRequest } from '../../agent/mode/user-input.ts'
import type { ApprovalBroker, ApprovalDecision, ApprovalRequest } from '../../agent/tool/approval.ts'
import type { ToolExecutionResult } from '../../agent/tool/definition.ts'
import type { PostToolDecision, PreToolDecision, ToolCallContext, ToolInterceptor } from '../../agent/tool/pipeline.ts'
import type { SpillRecord, SpillSlice, SpillStore } from '../../agent/tool/output-budget.ts'
import type {
  ContextSection, ContextSectionResolveInput, ContextSectionState,
} from '../../agent/context/types.ts'
import { captureContextSections } from '../../agent/context/section.ts'
import type { UsageCounters } from '../../observation/usage.ts'
import { arrayData, boundedText, objectValue, ownData } from '../common/data.ts'

const POLICY_LIMITS = Object.freeze({ interceptors: 128, contextSections: 64, identityBytes: 256 })

function captureHookRegistration(registration: HookRegistration): HookRegistration {
  const { id, matcher, timeoutMs, onFailure, async: background } = registration
  const handler: HookRegistration['handler'] = captureMethod(registration, 'handler', true)!
  return Object.freeze({ handler, ...id === undefined ? {} : { id }, ...matcher === undefined ? {} : { matcher },
    ...timeoutMs === undefined ? {} : { timeoutMs }, ...onFailure === undefined ? {} : { onFailure },
    ...background === undefined ? {} : { async: background } })
}

/** Capture the registration lists before the definition or session is used. */
export function captureLifecycleHookOptions(value: unknown): { readonly lifecycleHooks?: LifecycleHooksConfig } {
  if (value === undefined) return {}
  const sources: readonly unknown[] = Array.isArray(value) ? value : [value]
  const lifecycleHooks = sources.map(config => {
    const source = objectValue(config)
    const entries: [string, readonly HookRegistration[]][] = []
    for (const event of HOOK_EVENT_NAMES) {
      const registrations = ownData(source, event, false)
      if (registrations === undefined) continue
      if (!Array.isArray(registrations)) throw new TypeError('Lifecycle hook registrations must be an array')
      entries.push([event, Object.freeze(registrations.map(captureHookRegistration))])
    }
    return Object.freeze(Object.fromEntries(entries)) as HooksConfig
  })
  return { lifecycleHooks: Object.freeze(lifecycleHooks) }
}

/** Detach every section reference before an agent method can swap one. */
export function captureRuntimeContextSections(value: unknown): readonly ContextSection[] | undefined {
  if (value === undefined) return undefined
  return captureContextSections(arrayData(value, POLICY_LIMITS.contextSections).map((entry) => {
    const source = objectValue(entry)
    const id = boundedText(ownData(source, 'id'), POLICY_LIMITS.identityBytes)
    const resolve = captureMethod<
      [ContextSectionResolveInput],
      Promise<ContextSectionState | undefined> | ContextSectionState | undefined
    >(source, 'resolve', true)!
    const retraction = ownData(source, 'retractionText', false)
    return {
      id,
      resolve,
      ...retraction === undefined
        ? {}
        : { retractionText: boundedText(retraction, POLICY_LIMITS.identityBytes * 16) },
    }
  }))
}

export function captureApprovalBroker(value: unknown): ApprovalBroker | undefined {
  if (value === undefined) return undefined
  const source = objectValue(value)
  const request = captureMethod<[ApprovalRequest, AbortSignal?], Promise<ApprovalDecision>>(source, 'request', true)!
  return Object.freeze({ request })
}

export function captureUserInputBroker(value: unknown): UserInputBroker | undefined {
  if (value === undefined) return undefined
  const source = objectValue(value)
  const request = captureMethod<[UserInputRequest, AbortSignal?], Promise<UserInputDecision>>(source, 'request', true)!
  return Object.freeze({ request })
}

export function captureSpillStore(value: unknown): SpillStore | undefined {
  if (value === undefined) return undefined
  const source = objectValue(value)
  const save = captureMethod<
    [string, { toolName: string; callId: string }], Promise<SpillRecord> | SpillRecord
  >(source, 'save', true)!
  const read = captureMethod<
    [string, { offset: number; limit: number }], Promise<SpillSlice | undefined> | SpillSlice | undefined
  >(source, 'read', true)!
  const search = captureMethod<
    [string, string, number], Promise<readonly string[] | undefined> | readonly string[] | undefined
  >(source, 'search', true)!
  return Object.freeze({ save, read, search })
}

export function captureInterceptors(value: unknown): readonly ToolInterceptor[] | undefined {
  if (value === undefined) return undefined
  return Object.freeze(arrayData(value, POLICY_LIMITS.interceptors).map((entry) => {
    const source = objectValue(entry)
    const name = boundedText(ownData(source, 'name'), POLICY_LIMITS.identityBytes)
    const rewritesArguments: ToolInterceptor['rewritesArguments'] = captureMethod(source, 'rewritesArguments', false)
    const permission: ToolInterceptor['permission'] = captureMethod(source, 'permission', false)
    const denied: ToolInterceptor['denied'] = captureMethod(source, 'denied', false)
    const before = captureMethod<[ToolCallContext, () => Promise<PreToolDecision>],
      Promise<PreToolDecision>>(source, 'before', false)
    const around = captureMethod<[ToolCallContext, () => Promise<ToolExecutionResult>],
      Promise<ToolExecutionResult>>(source, 'around', false)
    const after = captureMethod<[
      ToolCallContext, ToolExecutionResult, () => Promise<PostToolDecision>,
    ], Promise<PostToolDecision>>(source, 'after', false)
    return Object.freeze({ name, ...(before === undefined ? {} : { before }),
      ...(rewritesArguments === undefined ? {} : { rewritesArguments }),
      ...(permission === undefined ? {} : { permission }), ...(denied === undefined ? {} : { denied }),
      ...(around === undefined ? {} : { around }), ...(after === undefined ? {} : { after }) })
  }))
}

export function captureTurnHooks(value: unknown): TurnHooks | undefined {
  if (value === undefined) return undefined
  const source = objectValue(value)
  const afterToolBatch: TurnHooks['afterToolBatch'] = captureMethod(source, 'afterToolBatch', false)
  const beforeStep = captureMethod<Parameters<NonNullable<TurnHooks['beforeStep']>>,
    ReturnType<NonNullable<TurnHooks['beforeStep']>>>(source, 'beforeStep', false)
  const onRequestError = captureMethod<Parameters<NonNullable<TurnHooks['onRequestError']>>,
    ReturnType<NonNullable<TurnHooks['onRequestError']>>>(source, 'onRequestError', false)
  const checkpoint = captureMethod<Parameters<NonNullable<TurnHooks['checkpoint']>>,
    ReturnType<NonNullable<TurnHooks['checkpoint']>>>(source, 'checkpoint', false)
  const beforeCompletion = captureMethod<Parameters<NonNullable<TurnHooks['beforeCompletion']>>,
    ReturnType<NonNullable<TurnHooks['beforeCompletion']>>>(source, 'beforeCompletion', false)
  const onTerminalRecovery = captureMethod<Parameters<NonNullable<TurnHooks['onTerminalRecovery']>>,
    ReturnType<NonNullable<TurnHooks['onTerminalRecovery']>>>(source, 'onTerminalRecovery', false)
  const onTurnEnd = captureMethod<Parameters<NonNullable<TurnHooks['onTurnEnd']>>,
    ReturnType<NonNullable<TurnHooks['onTurnEnd']>>>(source, 'onTurnEnd', false)
  return Object.freeze({ ...(beforeStep === undefined ? {} : { beforeStep }),
    ...(afterToolBatch === undefined ? {} : { afterToolBatch }),
    ...(onRequestError === undefined ? {} : { onRequestError }),
    ...(beforeCompletion === undefined ? {} : { beforeCompletion }),
    ...(onTerminalRecovery === undefined ? {} : { onTerminalRecovery }),
    ...(checkpoint === undefined ? {} : { checkpoint }),
    ...(onTurnEnd === undefined ? {} : { onTurnEnd }) })
}

function validateEstimateTimeout(estimateTimeoutMs: unknown): void {
  if (estimateTimeoutMs !== undefined && (typeof estimateTimeoutMs !== 'number'
    || !Number.isSafeInteger(estimateTimeoutMs) || estimateTimeoutMs < 1 || estimateTimeoutMs > 2_147_483_647)) {
    throw new TypeError('Runtime usage estimateTimeoutMs is invalid')
  }
}

export function captureUsagePolicy(value: unknown): UsagePolicy | undefined {
  if (value === undefined) return undefined
  const source = objectValue(value)
  const onMissing = ownData(source, 'onMissing', false)
  if (onMissing !== undefined && onMissing !== 'warn' && onMissing !== 'estimate' && onMissing !== 'fail') {
    throw new TypeError('Runtime usage policy is invalid')
  }
  const estimatorValue = ownData(source, 'estimator', false)
  const estimateTimeoutMs = ownData(source, 'estimateTimeoutMs', false)
  validateEstimateTimeout(estimateTimeoutMs)
  let estimator: UsageEstimator | undefined
  if (estimatorValue !== undefined) {
    const estimatorSource = objectValue(estimatorValue)
    const id = boundedText(ownData(estimatorSource, 'id'), POLICY_LIMITS.identityBytes)
    const estimate = captureMethod<[UsageEstimationInput], UsageCounters | Promise<UsageCounters>>(
      estimatorSource, 'estimate', true,
    )!
    estimator = Object.freeze({ id, estimate })
  }
  return Object.freeze({ ...(onMissing === undefined ? {} : { onMissing }),
    ...(estimateTimeoutMs === undefined ? {} : { estimateTimeoutMs }),
    ...(estimator === undefined ? {} : { estimator }) }) as UsagePolicy
}

function captureMethod<Args extends readonly unknown[], Result>(
  receiver: object,
  key: string,
  required: boolean,
): ((...args: Args) => Result) | undefined {
  let method: unknown
  try { method = Reflect.get(receiver, key) }
  catch { throw new TypeError(`Runtime policy method '${key}' could not be captured`) }
  if (method === undefined && !required) return undefined
  if (typeof method !== 'function') throw new TypeError(`Runtime policy method '${key}' is invalid`)
  return (...args: Args): Result => Reflect.apply(method, receiver, args) as Result
}
