import { createUserMessage } from '../../message/index.ts'
import type { UserMessage } from '../../message/index.ts'
import type { RunAccountingPort } from '../accounting/contracts.ts'
import type { SdkLogger } from '../../logging/types.ts'
import { errorCodeOf } from '../../errors/thrown-value.ts'
import { validateDetachedContent } from '../history/validation-content.ts'
import { raceWithSignal } from '../tool/pipeline-support.ts'
import {
  DEFAULT_HOOK_TIMEOUT_MS, HOOK_MATCH_FIELD, type HookBaseInput, type HookEventInputMap, type HookEventName,
  type HookInput, type HookOutput, type HookRegistration, type HooksConfig,
} from './types.ts'

export type LifecycleHooksConfig = HooksConfig | readonly HooksConfig[]
type Identity = Omit<HookBaseInput, 'hookEventName' | 'signal'>

export interface HookMessageEvent extends Identity {
  readonly type: 'hook-system-message'
  readonly hookEventName: HookEventName
  readonly message: string
}

type Output = {
  [E in HookEventName]: HookOutput<E>
}[HookEventName] & {
  decision?: 'allow' | 'ask' | 'deny' | 'abort' | 'block'
  reason?: string
  additionalContext?: string
  updatedArgs?: unknown
  updatedResult?: HookOutput<'PostToolUse'>['updatedResult']
  updatedPrompt?: string
  customInstructions?: string
}

const priorities = {
  PreToolUse: ['allow', 'ask', 'deny'],
  PermissionRequest: ['allow', 'deny', 'abort'],
  PreModelSwitch: ['allow', 'deny'],
  UserPromptSubmit: ['block'], PostToolUse: ['block'], PostToolBatch: ['block'], Stop: ['block'],
  PreCompact: ['block'], SubagentStart: ['block'], SubagentStop: ['block'],
  TaskCreated: ['block'], TaskCompleted: ['block'],
} satisfies Partial<Record<HookEventName, readonly string[]>>

const strings = [
  'stopReason', 'systemMessage', 'additionalContext', 'reason', 'updatedPrompt', 'customInstructions',
] as const
const replacements = ['updatedArgs', 'updatedPrompt', 'updatedResult'] as const
const eventFields: Partial<Record<HookEventName, readonly (keyof Output)[]>> = {
  SessionStart: ['additionalContext'],
  UserPromptSubmit: ['updatedPrompt', 'additionalContext'],
  PreToolUse: ['updatedArgs', 'additionalContext'],
  PermissionRequest: ['updatedArgs'],
  PermissionDenied: ['additionalContext'],
  PostToolUse: ['updatedResult', 'additionalContext'],
  PostToolUseFailure: ['additionalContext'],
  PostToolBatch: ['additionalContext'],
  PreCompact: ['customInstructions'],
  PostCompact: ['additionalContext'],
  SubagentStart: ['additionalContext'],
  PostModelSwitch: ['additionalContext'],
}

function matches(event: HookEventName, input: object, matcher: HookRegistration['matcher']): boolean {
  const field = (HOOK_MATCH_FIELD as Partial<Record<HookEventName, string>>)[event]
  if (field === undefined || matcher === undefined || matcher === '*') return true
  const value = field.split('.').reduce<unknown>((current, key) =>
    typeof current === 'object' && current !== null ? (current as Record<string, unknown>)[key] : undefined, input)
  if (typeof value !== 'string') return false
  return typeof matcher === 'string' ? matcher.split('|').includes(value) : new RegExp(matcher).test(value)
}

function selectedOutput(value: object, event: HookEventName, background: boolean, blocking: boolean): Output {
  const fields: (keyof Output)[] = background ? ['systemMessage', 'additionalContext'] :
    ['systemMessage', 'continue', 'stopReason', ...eventFields[event] ?? []]
  if (blocking && !background) fields.push('decision', 'reason')
  const source = value as Output
  return Object.fromEntries(fields.filter(key => Object.hasOwn(source, key)).map(key => [key, source[key]]))
}

function validate(value: unknown, policy: HandlerPolicy, background: boolean): Output {
  if (value === undefined) return {}
  if (typeof value !== 'object' || value === null || Array.isArray(value)) throw new TypeError('invalid hook output')
  const { event, decisions } = policy
  const output = selectedOutput(value, event, background, decisions.length > 0)
  for (const key of strings) {
    if (output[key] !== undefined && typeof output[key] !== 'string') throw new TypeError(`invalid hook output: ${key}`)
  }
  validateCommon(output)
  if (output.decision !== undefined && !decisions.includes(output.decision)) {
    throw new TypeError('invalid hook decision')
  }
  validateUpdatedResult(output)
  return output
}

function validateUpdatedResult(output: Output): void {
  if (output.updatedResult === undefined) return
  output.updatedResult = structuredClone(output.updatedResult)
  validateDetachedContent(output.updatedResult, 'updatedResult')
}

function validateCommon(output: Output): void {
  if (output.continue !== undefined && typeof output.continue !== 'boolean') {
    throw new TypeError('invalid hook continue')
  }
}

function sameReplacement(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true
  if (left === null || right === null || typeof left !== 'object' || typeof right !== 'object') return false
  return sameReplacementObjects(left, right)
}

function sameReplacementObjects(left: object, right: object): boolean {
  const prototype: unknown = Object.getPrototypeOf(left)
  if (prototype !== Object.getPrototypeOf(right)) return false
  if (left instanceof Date && right instanceof Date) return Object.is(left.getTime(), right.getTime())
  if (Array.isArray(left) && Array.isArray(right)) {
    if (left.length !== right.length) return false
  } else if (prototype !== Object.prototype && prototype !== null) return false
  return sameReplacementProperties(left as Record<string, unknown>, right as Record<string, unknown>)
}

function sameReplacementProperties(left: Record<string, unknown>, right: Record<string, unknown>): boolean {
  const keys = Object.keys(left)
  return keys.length === Object.keys(right).length
    && keys.every(key => Object.hasOwn(right, key) && sameReplacement(left[key], right[key]))
}

function failureOutput(decisions: readonly string[], reason: string): Output {
  if (decisions.includes('deny')) return { decision: 'deny', reason }
  if (decisions.includes('block')) return { decision: 'block', reason }
  return {}
}

export function hookError(error: unknown): { message: string; code?: string } {
  const code = errorCodeOf(error)
  return { message: error instanceof Error ? error.message : String(error),
    ...(typeof code === 'string' ? { code } : {}) }
}

export function hookContext(text: string): UserMessage {
  return createUserMessage({ source: { kind: 'app', producer: 'lifecycle-hooks' }, content: [{ type: 'text', text }] })
}

export class LifecycleHookStop extends Error {
  readonly code = 'LIFECYCLE_HOOK_STOP'
}

export function hookStopped(reason: string): Error {
  return new LifecycleHookStop(reason)
}

export class LifecycleRegistry {
  private readonly sources: readonly HooksConfig[]

  constructor(config: LifecycleHooksConfig) {
    this.sources = Array.isArray(config) ? [...config] : [config as HooksConfig]
  }

  matchesTool(event: 'PreToolUse' | 'PermissionRequest', toolName: string): boolean {
    return this.registrations(event).some(registration =>
      !registration.async && matches(event, { toolName }, registration.matcher))
  }

  registrations<E extends HookEventName>(event: E): readonly HookRegistration<E>[] {
    return this.sources.flatMap(source => source[event] ?? []) as readonly HookRegistration<E>[]
  }
}

type PendingOutput = { event: HookEventName; name: string; position: Identity; result?: InvocationResult | null }
export interface LifecycleInbox {
  pending: PendingOutput[]
  context: string[]
  controller: AbortController
}

export function lifecycleInbox(): LifecycleInbox {
  return { pending: [], context: [], controller: new AbortController() }
}

export function discardLifecycleInbox(inbox: LifecycleInbox): void {
  inbox.controller.abort()
  inbox.pending.length = 0
  inbox.context.length = 0
}
type ScopeOptions = {
  emit: (event: HookMessageEvent) => void | Promise<void>
  accounting?: RunAccountingPort
  logger?: SdkLogger
  inbox?: LifecycleInbox
}
type InvocationResult = {
  output: Output
  operation: string | undefined
  failure?: { status: 'error' | 'aborted'; error: Error }
}
type HandlerResult = InvocationResult & { name: string; registration: { onFailure?: 'ignore' | 'block' } }
type HandlerPolicy = { event: HookEventName; signal: AbortSignal; name: string; decisions: readonly string[] }

export class LifecycleScope {
  private readonly inbox: LifecycleInbox
  private position: Identity = {}
  private stopReason: string | undefined
  private startedWorker = false

  constructor(
    readonly registry: LifecycleRegistry,
    readonly identity: Identity,
    readonly signal: AbortSignal,
    private readonly options: ScopeOptions,
  ) {
    this.inbox = options.inbox ?? lifecycleInbox()
  }

  discardBackground(): void {
    discardLifecycleInbox(this.inbox)
  }

  setPosition(position: Identity): void {
    this.position = position
  }

  assertRunning(): void {
    if (this.stopReason !== undefined) throw hookStopped(this.stopReason)
    this.signal.throwIfAborted()
  }

  get workerStarted(): boolean {
    return this.startedWorker
  }

  async flush(): Promise<readonly UserMessage[]> {
    for (let index = 0; index < this.inbox.pending.length;) {
      const entry = this.inbox.pending[index]!
      if (entry.result === undefined) { index++; continue }
      this.inbox.pending.splice(index, 1)
      if (entry.result === null) continue
      // The run that launched a background hook may have already finalized.
      this.recordCompletion(entry.name, entry.result.failure?.status ?? 'success', entry.result.failure?.error)
      await this.publish(entry.event, entry.result.output, entry.position)
    }
    const context = this.inbox.context.splice(0)
    return context.length === 0 ? [] : [hookContext(context.join('\n\n'))]
  }

  private recordCompletion(name: string, status: 'success' | 'error' | 'aborted', error?: Error): void {
    const operation = this.options.accounting?.startOperation('hook', { data: { name } })
    this.endOperation(operation, status, error)
  }

  private async publish(event: HookEventName, output: Output, position: Identity): Promise<void> {
    if (output.additionalContext) this.inbox.context.push(output.additionalContext)
    if (output.systemMessage) await this.options.emit({
      ...this.identity, ...position, type: 'hook-system-message', hookEventName: event, message: output.systemMessage,
    })
  }

  async notify(event: HookEventName, message: string): Promise<void> {
    await this.publish(event, { systemMessage: message }, this.position)
  }

  async fire<E extends HookEventName>(
    event: E, payload: HookEventInputMap[E], signal = this.signal, position: Identity = this.position,
  ): Promise<HookOutput<E>> {
    if (event === 'SubagentStart') this.startedWorker = true
    const decisions = (priorities as Partial<Record<HookEventName, readonly string[]>>)[event] ?? []
    const results = await this.runHandlers(event, payload, { signal, decisions, position })
    if (!Array.isArray(results)) return results as HookOutput<E>
    this.finalizeResults(event, results, decisions)
    const merged: Output = {}
    for (const { output } of results) {
      await this.publish(event, output, position)
      if (output.continue === false) this.stopReason ??= output.stopReason ?? event + ' hook stopped the run'
      this.merge(merged, output, decisions)
    }
    return merged as HookOutput<E>
  }

  private async runHandlers<E extends HookEventName>(
    event: E, payload: HookEventInputMap[E],
    { signal, position, decisions }: { signal: AbortSignal; position: Identity; decisions: readonly string[] },
  ): Promise<HandlerResult[] | Output> {
    const matching = this.registry.registrations(event).flatMap((registration, index) =>
      matches(event, payload, registration.matcher)
        ? [{ registration, name: registration.id ?? event + '#' + index }] : [])
    if (matching.length === 0) return []
    let inputs: Omit<HookInput<E>, 'signal'>[]
    try {
      const fields = { ...this.identity, ...position, ...payload, hookEventName: event }
      const snapshot = structuredClone(fields) as unknown as Omit<HookInput<E>, 'signal'>
      // Make isolated copies before invoking any handler. Reuse the snapshot for the first handler to save a copy.
      inputs = matching.map((_, index) => index === 0 ? snapshot : structuredClone(snapshot))
    } catch {
      const error = new Error(`hook input for ${event} could not be copied`)
      this.recordCompletion(event, 'error', error)
      this.logFailure(event, error)
      return failureOutput(decisions, error.message)
    }
    const results = await Promise.all(matching.map(async ({ registration, name }, index) => {
      // Tool and turn signals also abort when their iterators finish normally.
      const parent = registration.async && !signal.aborted
        ? AbortSignal.any([this.signal, this.inbox.controller.signal]) : signal
      const pending = this.invoke(registration, inputs[index]!, { event, signal: parent, name, decisions })
      if (!registration.async) return { name, registration, ...await pending }
      const entry: PendingOutput = { event, name, position: { ...this.identity, ...position } }
      this.inbox.pending.push(entry)
      void pending.then(result => { entry.result = result }, () => { entry.result = null })
      return undefined
    }))
    return results.filter(output => output !== undefined)
  }

  private finalizeResults(event: HookEventName, results: HandlerResult[], decisions: readonly string[]): void {
    const failures = new Map<HandlerResult, string>()
    for (const key of replacements) {
      const writers = results.filter(entry => entry.output[key] !== undefined)
      if (writers.every(entry => sameReplacement(writers[0]?.output[key], entry.output[key]))) continue
      for (const writer of writers) failures.set(writer, 'conflicting hook outputs for ' + event + '.' + key)
    }
    for (const result of results) {
      const reason = failures.get(result)
      if (reason === undefined) {
        this.endOperation(result.operation, 'success')
        continue
      }
      const error = new Error(reason)
      this.endOperation(result.operation, 'error', error)
      this.logFailure(result.name, error)
      result.output = result.registration.onFailure === 'block' ? failureOutput(decisions, reason) : {}
    }
  }

  private merge(target: Output, output: Output, decisions: readonly string[]): void {
    const priority = decisions.indexOf(target.decision ?? '')
    if (output.decision !== undefined && decisions.indexOf(output.decision) > priority) {
      target.decision = output.decision
      if (output.reason === undefined) delete target.reason
      else target.reason = output.reason
    }
    if (output.updatedArgs !== undefined) target.updatedArgs = output.updatedArgs
    if (output.updatedPrompt !== undefined) target.updatedPrompt = output.updatedPrompt
    if (output.updatedResult !== undefined) target.updatedResult = output.updatedResult
    if (output.customInstructions !== undefined) {
      target.customInstructions = [target.customInstructions, output.customInstructions].filter(Boolean).join('\n')
    }
  }

  private logFailure(name: string, error: unknown): void {
    this.options.logger?.warn('Lifecycle hook failed', { name, ...hookError(error) })
  }

  private endOperation(operation: string | undefined, status: 'success' | 'error' | 'aborted', error?: unknown): void {
    if (operation !== undefined) this.options.accounting?.endOperation(operation, status, { error })
  }

  private async invoke<E extends HookEventName>(
    registration: HookRegistration<E>, input: Omit<HookInput<E>, 'signal'>, policy: HandlerPolicy,
  ): Promise<InvocationResult> {
    const { signal: parent, name } = policy
    // Background handlers can finish after the run ledger has closed.
    const operation = registration.async
      ? undefined : this.options.accounting?.startOperation('hook', { data: { name } })
    let timer: ReturnType<typeof setTimeout> | undefined
    const controller = new AbortController()
    try {
      const timeout = registration.timeoutMs ?? DEFAULT_HOOK_TIMEOUT_MS
      if (!Number.isSafeInteger(timeout) || timeout <= 0 || timeout > 0x7fff_ffff) {
        throw new RangeError('invalid hook timeout')
      }
      const expired = new Error('hook ' + name + ' timed out after ' + timeout + 'ms')
      timer = setTimeout(() => controller.abort(expired), timeout)
      const signal = AbortSignal.any([parent, controller.signal])
      signal.throwIfAborted()
      const output = validate(await raceWithSignal(Promise.resolve().then(() => {
        signal.throwIfAborted()
        return registration.handler({ ...input, signal } as HookInput<E>)
      }), signal), policy, registration.async === true)
      for (const key of replacements) JSON.stringify(output[key])
      return { output, operation }
    } catch {
      return this.invocationFailure(policy, operation, controller.signal.aborted, registration.onFailure)
    } finally {
      clearTimeout(timer)
    }
  }

  private invocationFailure(
    { signal, name, decisions }: HandlerPolicy, operation: string | undefined,
    timedOut: boolean, onFailure: HookRegistration['onFailure'],
  ): InvocationResult {
    const message = timedOut ? 'hook timed out' : 'hook failed'
    const error = new Error(signal.aborted ? 'hook cancelled' : message)
    const status = signal.aborted ? 'aborted' : 'error'
    this.endOperation(operation, status, error)
    if (!signal.aborted) this.logFailure(name, error)
    const output = onFailure === 'block' ? failureOutput(decisions, 'hook ' + name + ' failed') : {}
    return { output, operation: undefined, failure: { status, error } }
  }
}
