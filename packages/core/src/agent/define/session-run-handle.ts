import { contentHasDocument, contentHasImage } from '../../message/projection.ts'
import { ModelError } from '../../errors/model-error.ts'
import { diagnosticErrorCode } from '../../errors/diagnostic-code.ts'
import { bindCompactionAccounting } from '../memory/accounting-binding.ts'
import { toolCatalog } from './session/common.ts'
import type { AgentRunEvent, AgentRunOutcome } from '../mode/run-agent.ts'
import { waitForSettlement } from '../../async/index.ts'
import { RunEventBuffer } from '../accounting/event-buffer.ts'
import { AgentRunError, AGENT_ACCOUNTING_ERROR_CODES } from '../accounting/error.ts'
import type { RunReport } from '../accounting/delivery-types.ts'
import { createRunTerminalRecord, withTerminalDelivery } from '../accounting/delivery/terminal.ts'
import type { AgentInput, AgentInvocationOptions, AgentResponse, AgentRunHandle } from './session/types.ts'
import { deferred, messageOf, errorCodeOf } from './session/common.ts'
import type { ToolSourceRunReference } from '../tool/source-types.ts'
import { accountTraceEvent } from './session/trace-accounting.ts'
import { commitRuntimeMemory, loadRuntimeMemory } from './session/runtime-memory.ts'
import type { RuntimeSessionConfiguration } from './session/runtime-binding.ts'
import type { SessionRunHost, SessionRunLedger } from './session/run-host.ts'
import { bindSkillProviderLogger } from '../skill/provider/context.ts'
import type { OperationStatus } from '../../observation/index.ts'
import { sealRuntimeRun } from './session/run-seal.ts'
import type { SessionInputState } from './session/input-state.ts'
import { appendLifecycleInput, appendSessionInput, beginSessionLifecycle } from './session/run-input.ts'
import { createRuntimeLeaseState } from '../../internal/rust-runtime/lease-state.ts'
import type { RuntimeLeaseState } from '../../internal/rust-runtime/index.ts'

function sessionOperationStatus(
  signal: AbortSignal, outcome: AgentRunOutcome | undefined, failure: unknown,
): OperationStatus {
  if (signal.aborted || outcome?.reason.kind === 'aborted') return 'aborted'
  if (failure !== undefined || outcome?.reason.kind === 'error') return 'error'
  return 'success'
}

type SessionTaskState = {
  host: SessionRunHost
  input: AgentInput | undefined
  invocation: AgentInvocationOptions
  signal: AbortSignal
  ledger: SessionRunLedger
  buffer: RunEventBuffer<AgentRunEvent>
  reportDeferred: ReturnType<typeof deferred<RunReport>>
  resultDeferred: ReturnType<typeof deferred<AgentResponse>>
  toolSourcesDeferred: ReturnType<typeof deferred<readonly ToolSourceRunReference[]>>
  toolSourceReferences: readonly ToolSourceRunReference[]
  spanOperations: Map<string, string>
  firstTurnSeq: number
  owned: AbortController
  terminal: RuntimeLeaseState
}

type SessionWorkResult = {
  failure: unknown
  outcome: AgentRunOutcome | undefined
  memoryState: Awaited<ReturnType<typeof loadRuntimeMemory>>['state'] | undefined
  toolSourceReferences: readonly ToolSourceRunReference[]
}

async function loadSessionMemory(
  host: SessionRunHost, runtime: RuntimeSessionConfiguration | undefined,
  signal: AbortSignal, ledger: SessionRunLedger,
): Promise<Awaited<ReturnType<typeof loadRuntimeMemory>>['state'] | undefined> {
  if (runtime?.memory === undefined) return undefined
  const prepared = await loadRuntimeMemory(
    runtime.memory, host.currentConversationId, host.definition.memory, { signal, ledger },
  )
  if (prepared.memory !== undefined) host.currentMemory = prepared.memory
  return prepared.state
}

async function prepareSessionTools(options: {
  host: SessionRunHost; runtime: RuntimeSessionConfiguration | undefined; signal: AbortSignal; ledger: SessionRunLedger;
  references: readonly ToolSourceRunReference[]
}): Promise<readonly ToolSourceRunReference[]> {
  const { host, runtime, signal, ledger, references } = options
  if (runtime?.prepareTools === undefined) return references
  const logger = ledger.modelInvocation.logger
  if (logger === undefined) throw new Error('runtime tool source logger is unavailable')
  const generation = runtime.prepareTools(signal, logger, [...host.catalog?.names() ?? [],
    ...host.definition.nativeTools.map(tool => tool.name)])
  host.activeRuntimeCatalog = toolCatalog([], host.catalog, generation.tools)
  return generation.references
}

async function validateSessionModality(
  host: SessionRunHost, invocation: AgentInvocationOptions, signal: AbortSignal, kind: 'image' | 'document',
): Promise<void> {
  const policy = invocation[`${kind}Policy`]
  if (policy !== 'strict' || !host.history.messages().some(message =>
    (kind === 'image' ? contentHasImage(message.content) : contentHasDocument(message.content)))) return
  const config = host.callConfig(invocation)
  const model = await host.options.registry.resolveModelInfo(config.provider, config.model, signal)
  if (model.inputModalities !== undefined && !model.inputModalities.includes(kind)) {
    throw new ModelError(
      `model ${model.id} does not support required ${kind} input`,
      `UNSUPPORTED_${kind.toUpperCase()}_INPUT`,
    )
  }
}

function hasRecoveredAnswer(host: SessionRunHost): boolean {
  const last = host.currentHistory.messages().at(-1)
  return last?.source.kind === 'app' && last.source.producer === 'terminal-recovery'
}

async function consumeSessionEvents(options: {
  host: SessionRunHost; invocation: AgentInvocationOptions; signal: AbortSignal; ledger: SessionRunLedger;
  buffer: RunEventBuffer<AgentRunEvent>; spanOperations: Map<string, string>
}): Promise<AgentRunOutcome> {
  const { host, invocation, signal, ledger, buffer, spanOperations } = options
  let outcome: AgentRunOutcome | undefined
  for await (const event of host.runDefinition({ ...invocation, signal }, ledger)) {
    host.observeRoundBoundary(event); accountTraceEvent(ledger, spanOperations, event)
    if (event.type === 'agent-end') outcome = event.outcome
    buffer.push(event)
  }
  if (outcome === undefined) throw new Error(`agent session '${host.definition.id}' ended without agent-end`)
  if (signal.aborted) throw signal.reason ?? new Error('agent run was aborted')
  const recovered = hasRecoveredAnswer(host)
  if (!recovered && outcome.reason.kind === 'error' && outcome.reason.failure.code === 'USAGE_REQUIRED') {
    const error = new Error(outcome.reason.failure.message) as Error & { code: string }
    error.code = 'USAGE_REQUIRED'; throw error
  }
  return outcome
}

async function executeSessionWork(ctx: SessionTaskState): Promise<SessionWorkResult> {
  const { host, input, invocation, signal, ledger, buffer, toolSourcesDeferred, spanOperations } = ctx
  let toolSourceReferences = ctx.toolSourceReferences
  let failure: unknown
  let outcome: AgentRunOutcome | undefined
  let memoryState: Awaited<ReturnType<typeof loadRuntimeMemory>>['state'] | undefined
  try {
    const runtime = host.runtime()
    memoryState = await loadSessionMemory(host, runtime, signal, ledger)
    toolSourceReferences = await prepareSessionTools({
      host, runtime, signal, ledger, references: toolSourceReferences,
    })
    toolSourcesDeferred.resolve(toolSourceReferences)
    if (host.lifecycle.scope !== undefined) await beginSessionLifecycle(host, input, invocation)
    await host.prepareSkills(signal, ledger)
    if (host.lifecycle.scope === undefined) appendSessionInput(host, input, ledger)
    else await appendLifecycleInput(host, input, ledger)
    await validateSessionModality(host, invocation, signal, 'image')
    await validateSessionModality(host, invocation, signal, 'document')
    outcome = await consumeSessionEvents({ host, invocation, signal, ledger, buffer, spanOperations })
    if (runtime?.memory !== undefined && memoryState !== undefined && memoryState.status !== 'disabled') {
      await commitRuntimeMemory(runtime.memory, host.currentConversationId,
        { snapshot: host.currentMemory.snapshot(), state: memoryState }, { signal, ledger })
    }
  } catch (error: unknown) {
    failure = error; toolSourcesDeferred.resolve(toolSourceReferences)
  }
  return { failure, outcome, memoryState, toolSourceReferences }
}

type SessionPublication = { error: AgentRunError } | { response: AgentResponse }

function prepareSessionResult(
  ctx: SessionTaskState, failure: unknown, outcome: AgentRunOutcome | undefined, report: RunReport,
): SessionPublication {
  const { host, ledger, firstTurnSeq } = ctx
  if (failure === undefined && ledger.terminalAuditFailure) {
    const error = new Error('audit observation checkpoint failed after run finalization') as Error & { code: string }
    error.code = 'OBSERVABILITY_AUDIT_UNAVAILABLE'
    failure = error
  }
  if (failure !== undefined) {
    return { error: new AgentRunError(
      messageOf(failure),
      errorCodeOf(failure) ?? AGENT_ACCOUNTING_ERROR_CODES.RUN_FAILED,
      report,
      { cause: failure },
    ) }
  }

  const terminal = outcome as AgentRunOutcome
  const historyEvent = [...host.currentHistory.entries()].reverse()
    .find(entry => entry.seq >= firstTurnSeq && entry.event.kind === 'assistant')
    ?.event
  const assistantMessage = historyEvent?.kind === 'assistant' ? historyEvent.message : undefined
  return { response: Object.freeze({
    text: terminal.text,
    outcome: terminal,
    report,
    ...assistantMessage === undefined ? {} : { message: assistantMessage },
  }) }
}

function publishSessionResult(ctx: SessionTaskState, publication: SessionPublication): void {
  if ('error' in publication) {
    ctx.resultDeferred.reject(publication.error)
    ctx.buffer.fail(publication.error)
  } else {
    ctx.resultDeferred.resolve(publication.response)
    ctx.buffer.close()
  }
}

async function finishSessionTask(
  ctx: SessionTaskState, failure: unknown, outcome: AgentRunOutcome | undefined,
): Promise<void> {
  const { host, signal, ledger, reportDeferred, terminal } = ctx
  try { host.drainInjections() } catch (error) { failure ??= error }

  let report: RunReport
  try {
    const status = sessionOperationStatus(signal, outcome, failure)
    const ledgerReport = await ledger.finalize(status, outcome?.completed ?? false, failure)
    report = withTerminalDelivery(createRunTerminalRecord(ledgerReport), ledgerReport.delivery)
    reportDeferred.resolve(report)
  } catch (finalizeError: unknown) {
    rejectSessionTask(ctx, finalizeError)
    return
  }

  if (!terminal.isOpen()) return
  const publication = prepareSessionResult(ctx, failure, outcome, report)
  if (!terminal.completeIfOpen()) return
  try {
    publishSessionResult(ctx, publication)
  } catch (error) {
    rejectSessionPublication(ctx, error)
  } finally {
    host.releaseRun()
  }
}

function rejectSessionTask(ctx: SessionTaskState, failure: unknown): void {
  if (!ctx.terminal.completeIfOpen()) return
  rejectSessionPublication(ctx, failure)
  ctx.host.releaseRun()
}

function rejectSessionPublication(ctx: SessionTaskState, failure: unknown): void {
  ctx.reportDeferred.reject(failure)
  ctx.resultDeferred.reject(failure)
  ctx.buffer.fail(failure)
}

async function runSessionTask(ctx: SessionTaskState): Promise<void> {
  const work = await executeSessionWork({ ...ctx, toolSourceReferences: ctx.toolSourceReferences })
  const failed = !ctx.signal.aborted && (work.failure !== undefined || work.outcome?.reason.kind === 'error')
  await ctx.host.lifecycle.finishRun(work.failure !== undefined, failed, ctx.host.runtime()?.oneShot === true)
  await finishSessionTask(ctx, work.failure, work.outcome)
  ctx.toolSourceReferences = work.toolSourceReferences
}

type SessionHandleState = {
  host: SessionRunHost; ledger: SessionRunLedger; buffer: RunEventBuffer<AgentRunEvent>
  reportDeferred: ReturnType<typeof deferred<RunReport>>
  resultDeferred: ReturnType<typeof deferred<AgentResponse>>
  toolSourcesDeferred: ReturnType<typeof deferred<readonly ToolSourceRunReference[]>>
  task: Promise<void>; owned: AbortController
  terminal: RuntimeLeaseState
  currentToolSources: () => readonly ToolSourceRunReference[]
}

function makeSessionRunHandle(state: SessionHandleState): AgentRunHandle {
  const { buffer, reportDeferred, resultDeferred, toolSourcesDeferred, task } = state
  const { runId, traceId } = state.ledger
  let active: SessionHandleState | undefined = state
  const release = (): void => { active = undefined }
  void task.then(release, release)
  void resultDeferred.promise.catch(() => undefined)
  void reportDeferred.promise.catch(() => undefined)
  let iterated = false
  return Object.freeze({
    runId,
    traceId,
    toolSourceSnapshots: toolSourcesDeferred.promise,
    eventsSettled: task.then(() => undefined, () => undefined),
    result: resultDeferred.promise,
    report: reportDeferred.promise,
    seal: () => {
      const current = active
      if (current === undefined) return reportDeferred.promise
      const report = sealRuntimeRun({ ledger: current.ledger, buffer, report: reportDeferred, result: resultDeferred,
        toolSources: toolSourcesDeferred, currentToolSources: current.currentToolSources,
        terminal: current.terminal, abort: () => current.owned.abort(new Error('Agent run was sealed')),
        release: () => current.host.releaseRun() })
      release()
      return report
    },
    abort(reason?: unknown): void {
      if (active !== undefined && active.terminal.isOpen() && !active.owned.signal.aborted) {
        const error = new Error('Agent run was aborted')
        const code = diagnosticErrorCode(reason)
        active.owned.abort(code === undefined ? error : Object.assign(error, { code }))
      }
    },
    [Symbol.asyncIterator](): AsyncIterator<AgentRunEvent> {
      if (iterated) return (async function* () { throw new Error('an agent run handle can only be iterated once') })()
      iterated = true
      return (async function* () {
        let exhausted = false
        try {
          while (true) {
            const item = await buffer.take()
            if (item.done) { exhausted = true; break }
            yield item.value
          }
        } finally {
          if (!exhausted) {
            active?.owned.abort(new Error('agent event consumer stopped'))
            buffer.stop()
            await waitForSettlement(task, 30_000)
          }
        }
      })()
    },
  })
}

function bindSessionBoundaries(host: { readonly inputState: SessionInputState }): void {
  host.inputState.bindBoundaries()
}

function observeTeamInvocation(host: SessionRunHost, signal: AbortSignal): void {
  const team = host.options.team
  try { team?.team.observeInvocation?.(team.name ?? host.definition.id, signal) } catch { /* observer isolation */ }
}

export function createSessionRunHandle(
  host: SessionRunHost,
  input: AgentInput | undefined,
  invocation: AgentInvocationOptions,
  additionalInstructions?: string,
): AgentRunHandle {
  if (host.active) throw new Error(`agent session '${host.definition.id}' is already running`)
  host.drainInjections()
  const firstTurnSeq = host.currentHistory.entries().length + 1
  const owned = new AbortController()
  const terminal = createRuntimeLeaseState()
  const signal = invocation.signal === undefined
    ? owned.signal
    : AbortSignal.any([invocation.signal, owned.signal])
  const buffer = new RunEventBuffer<AgentRunEvent>(
    host.options.eventBufferLimits?.maxEvents,
    host.options.eventBufferLimits?.maxBytes,
  )
  const reportDeferred = deferred<RunReport>()
  const resultDeferred = deferred<AgentResponse>()
  const toolSourcesDeferred = deferred<readonly ToolSourceRunReference[]>()
  const ledger = host.createLedger()
  let toolSourceReferences: readonly ToolSourceRunReference[] = Object.freeze([])
  if (host.compactor !== undefined) bindCompactionAccounting(host.compactor, ledger)
  if (host.skillCatalog !== undefined) {
    bindSkillProviderLogger(host.skillCatalog, ledger.modelInvocation.logger)
  }
  host.lifecycle.scope = host.lifecycle.createScope(signal, event => { buffer.push(event) }, ledger)
  host.active = true
  observeTeamInvocation(host, signal)
  bindSessionBoundaries(host)
  host.activeAdditionalInstructions = additionalInstructions
  host.activeInvocation = invocation
  const spanOperations = new Map<string, string>()
  const state: SessionTaskState = {
    host, input, invocation, signal, ledger, buffer, reportDeferred, resultDeferred,
    toolSourcesDeferred, toolSourceReferences, spanOperations, firstTurnSeq, owned, terminal,
  }
  const task = (async (): Promise<void> => {
    await runSessionTask(state)
    toolSourceReferences = state.toolSourceReferences
  })()
  void task.catch(error => rejectSessionTask(state, error))
  void resultDeferred.promise.catch(() => undefined)
  void reportDeferred.promise.catch(() => undefined)
  return makeSessionRunHandle({
    host, ledger, buffer, reportDeferred, resultDeferred, toolSourcesDeferred, task, owned,
    terminal,
    currentToolSources: () => toolSourceReferences,
  })
}
