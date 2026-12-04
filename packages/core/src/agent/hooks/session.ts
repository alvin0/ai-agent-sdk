import type { UserMessage } from '../../message/index.ts'
import type { CallConfig } from '../../contract/call-config.ts'
import type { RunAccountingPort } from '../accounting/contracts.ts'
import type { AgentSession } from '../define/session.ts'
import { captureResumedObjective } from '../define/session/runtime-memory.ts'
import type { RunAgentOptions } from '../mode/run-agent.ts'
import { finishWorkerLifecycle, inspectPendingPrompts, submitPrompt } from './adapters.ts'
import type { CollaborationTask } from '../team/collaboration-types.ts'
import type { HooksConfig } from './types.ts'
import {
  discardLifecycleInbox, hookStopped, lifecycleInbox, LifecycleRegistry, LifecycleScope,
  type HookMessageEvent, type LifecycleHooksConfig,
} from './registry.ts'

type ModelBinding = Pick<CallConfig, 'provider' | 'model'>
const previousModels = new WeakMap<object, ModelBinding>()
const sessionLifecycles = new WeakMap<object, SessionLifecycle>()

export function sessionLifecycle(session: object): SessionLifecycle | undefined {
  return sessionLifecycles.get(session)
}

export function managedLifecycleOptions(
  common: LifecycleHooksConfig | undefined, local: LifecycleHooksConfig | undefined,
): { lifecycleHooks?: LifecycleHooksConfig } {
  if (common === undefined) return local === undefined ? {} : { lifecycleHooks: local }
  return { lifecycleHooks: [...sources(common), ...sources(local)] }
}

function sources(config: LifecycleHooksConfig | undefined): readonly HooksConfig[] {
  if (config === undefined) return []
  return Array.isArray(config) ? config : [config as HooksConfig]
}

async function modelSwitch(
  owner: object, scope: LifecycleScope, { provider, model }: ModelBinding, initial?: ModelBinding,
): Promise<void> {
  const previous = previousModels.get(owner) ?? initial
  const binding = { provider, model }
  if (previous !== undefined && (previous.model !== model || previous.provider !== provider)) {
    const input = { fromModel: previous.model, toModel: model, fromProvider: previous.provider, toProvider: provider }
    const decision = await scope.fire('PreModelSwitch', input)
    scope.assertRunning()
    const from = previous.provider + '/' + previous.model
    const to = provider + '/' + model
    if (decision.decision === 'deny') throw Object.assign(new Error(
      decision.reason ?? `Lifecycle hook denied model switch from '${from}' to '${to}'`,
    ), { code: 'LIFECYCLE_MODEL_SWITCH_DENIED' })
    previousModels.set(owner, binding)
    await scope.fire('PostModelSwitch', input)
    scope.assertRunning()
  } else {
    previousModels.set(owner, binding)
  }
}

export async function beginStandaloneLifecycle(options: RunAgentOptions, scope: LifecycleScope): Promise<void> {
  await scope.fire('SessionStart', { source: 'startup' })
  if (options.system) await scope.fire('InstructionsLoaded', { source: 'agent-system', loadReason: 'session-start' })
  scope.assertRunning()
  await modelSwitch(options.history, scope, options.config)
  await inspectPendingPrompts(scope, options.history)
}

export async function endStandaloneLifecycle(scope: LifecycleScope, failed: boolean): Promise<void> {
  await scope.fire('SessionEnd', { reason: failed ? 'error' : 'close' }, new AbortController().signal)
}

/** Tracks started lifecycles through their owning sessions. */
export class SessionLifecycleTracker {
  private readonly sessions = new Set<WeakRef<AgentSession>>()
  private readonly finalizers = typeof FinalizationRegistry === 'function'
    ? new FinalizationRegistry<WeakRef<AgentSession>>(ref => { this.sessions.delete(ref) })
    : undefined
  private sweepAt = 64

  get size(): number { return this.sessions.size }

  add(session: AgentSession, ref: WeakRef<AgentSession>): void {
    this.sessions.add(ref)
    if (this.finalizers !== undefined) this.finalizers.register(session, ref, ref)
    else if (this.sessions.size >= this.sweepAt) this.sweep()
  }

  delete(ref: WeakRef<AgentSession>): void {
    this.sessions.delete(ref)
    this.finalizers?.unregister(ref)
  }

  private sweep(): void {
    for (const ref of this.sessions) {
      if (ref.deref() === undefined) this.sessions.delete(ref)
    }
    this.sweepAt = Math.max(64, this.sessions.size * 2)
  }

  close(): Promise<PromiseSettledResult<void>[]> {
    const closing: Promise<void>[] = []
    for (const ref of this.sessions) {
      this.delete(ref)
      const session = ref.deref()
      if (session !== undefined) closing.push(session.lifecycle.close())
    }
    return Promise.allSettled(closing)
  }
}

export class SessionLifecycle {
  readonly registry: LifecycleRegistry | undefined
  scope: LifecycleScope | undefined
  private inbox = lifecycleInbox()
  private startedIdentity: HookMessageEventIdentity | undefined
  private closed = false
  private ending: Promise<void> | undefined
  private trackedBy: SessionLifecycleTracker | undefined
  private reportedSkills = new Set<string>()
  private readonly sessionRef: WeakRef<AgentSession>
  source: 'startup' | 'resume' = 'startup'

  constructor(session: AgentSession) {
    this.sessionRef = new WeakRef(session)
    const config = session.options.lifecycleHooks
    this.registry = config === undefined ? undefined : new LifecycleRegistry(config)
    if (this.registry !== undefined) sessionLifecycles.set(session, this)
  }

  trackIn(lifecycles: SessionLifecycleTracker): void {
    this.trackedBy = lifecycles
  }

  assertOpen(): void {
    if (this.closed) throw new Error('agent session is closed')
  }

  createScope(signal: AbortSignal, emit?: (event: HookMessageEvent) => void, accounting?: RunAccountingPort) {
    const session = this.sessionRef.deref()
    if (this.registry === undefined || session === undefined) return undefined
    const identity = {
      conversationId: session.conversationId,
      ...(accounting === undefined ? {} : { runId: accounting.runId }),
      ...workerIdentity(session),
    }
    const logger = accounting?.modelInvocation.logger
    return new LifecycleScope(this.registry, identity, signal, {
      emit: emit ?? (() => undefined), inbox: this.inbox,
      ...(accounting === undefined ? {} : { accounting }), ...(logger === undefined ? {} : { logger }),
    })
  }

  async begin(binding: ModelBinding, task?: string, initialModel?: ModelBinding): Promise<void> {
    await this.ending
    const scope = this.scope
    const session = this.sessionRef.deref()
    if (scope === undefined || session === undefined) return
    scope.signal.throwIfAborted()
    this.assertOpen()
    if (this.startedIdentity === undefined) {
      const { runId: _runId, ...identity } = scope.identity
      this.startedIdentity = identity
      this.trackedBy?.add(session, this.sessionRef)
      await scope.fire('SessionStart', { source: this.source })
      scope.assertRunning()
      if (session.systemInstructions()) await scope.fire('InstructionsLoaded', {
        source: session.definition.id, loadReason: 'session-start',
      })
    }
    scope.assertRunning()
    await modelSwitch(this, scope, binding, initialModel)
    if (session.activeAdditionalInstructions) await scope.fire('InstructionsLoaded', {
      source: 'invocation-instructions', loadReason: 'lazy',
    })
    scope.assertRunning()
    await this.beginWorker(scope, task ?? session.options.team?.lifecycleTask)
  }

  private async beginWorker(scope: LifecycleScope, task: string | undefined): Promise<void> {
    const { agentId, agentType } = scope.identity
    if (agentId === undefined) return
    const output = await scope.fire('SubagentStart', { agentId,
      ...(agentType === undefined ? {} : { agentType }), ...(task === undefined ? {} : { task }),
    })
    scope.assertRunning()
    if (output.decision === 'block') throw hookStopped(output.reason ?? 'subagent start blocked by hook')
  }

  async prompt(message: UserMessage): Promise<UserMessage> {
    if (this.scope === undefined) return message
    return await submitPrompt(this.scope, message)
  }

  async inspectStoredPrompts(): Promise<void> {
    const scope = this.scope
    const session = this.sessionRef.deref()
    if (!scope || !session || scope.registry.registrations('UserPromptSubmit').length === 0) return
    await inspectPendingPrompts(scope, session.history, scope.signal)
    captureResumedObjective(session.memory, session.history, session.definition.memory.autoCaptureObjective)
  }

  async skills(): Promise<void> {
    const scope = this.scope
    if (scope === undefined) return
    for (const skill of this.sessionRef.deref()?.skills?.activatedSummaries() ?? []) {
      if (this.reportedSkills.has(skill.id)) continue
      this.reportedSkills.add(skill.id)
      await scope.fire('InstructionsLoaded', { source: skill.source, id: skill.id, loadReason: 'skill-activated' })
      scope.assertRunning()
    }
  }

  async task(action: string, task: CollaborationTask, signal: AbortSignal): Promise<void> {
    if (action !== 'create' && action !== 'complete') return
    const scope = this.scope ?? this.createScope(signal, event => {
      void Promise.resolve().then(() => this.sessionRef.deref()?.options.onEvent?.(event)).catch(() => undefined)
    })
    if (scope === undefined) return
    const payload = { taskId: task.id, subject: task.title,
      ...(task.owner === undefined ? {} : { assignee: task.owner }) }
    const output = action === 'create'
      ? await scope.fire('TaskCreated', { ...payload, description: task.notes }, signal)
      : await scope.fire('TaskCompleted', payload, signal)
    scope.assertRunning()
    if (output.decision === 'block') throw Object.assign(
      new Error(output.reason ?? 'task mutation blocked by hook'), { code: 'LIFECYCLE_TASK_BLOCKED' },
    )
  }

  /** End the lifecycle during owner shutdown. */
  close(): Promise<void> { return this.end('close') }

  async finishRun(threw: boolean, failed: boolean, oneShot: boolean): Promise<void> {
    const scope = this.scope
    if (scope === undefined) return
    if (threw) {
      try { await finishWorkerLifecycle(scope, '') }
      catch { /* Lifecycle teardown cannot replace the run failure. */ }
    }
    if (failed || oneShot) {
      try { await this.end(failed ? 'error' : 'close', scope) }
      catch { /* Lifecycle teardown cannot replace the run outcome. */ }
    }
  }

  async end(reason: 'close' | 'reset' | 'error', scope?: LifecycleScope): Promise<void> {
    if (reason === 'close') this.closed = true
    const inbox = this.inbox
    if (reason !== 'error') this.inbox = lifecycleInbox()
    const identity = this.startedIdentity
    if (identity === undefined) {
      if (reason !== 'error') discardLifecycleInbox(inbox)
      return await this.ending
    }
    this.startedIdentity = undefined
    this.source = 'startup'
    this.reportedSkills = new Set()
    if (reason !== 'error') {
      previousModels.delete(this)
    }
    const signal = new AbortController().signal
    const eventScope = scope ?? new LifecycleScope(this.registry!, identity, signal, { emit: () => undefined, inbox })
    const ending = eventScope.fire('SessionEnd', { reason }, signal)
      .then(() => undefined)
      .finally(() => { if (reason !== 'error') discardLifecycleInbox(inbox) })
    this.ending = ending
    try { await ending } finally {
      if (this.ending === ending) {
        this.ending = undefined
        this.trackedBy?.delete(this.sessionRef)
      }
    }
  }
}

type HookMessageEventIdentity = Omit<HookMessageEvent, 'type' | 'hookEventName' | 'message'>

function workerIdentity(session: AgentSession) {
  const team = session.options.team
  return team?.role === 'peer' ? { agentId: session.definition.id, agentType: team.agentType ?? 'worker' } : {}
}
